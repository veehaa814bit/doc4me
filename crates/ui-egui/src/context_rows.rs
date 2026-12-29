//! The proofing rows of the page's shortcut menu — suggestions, Ignore All, Synonyms — and which
//! word they are for.
//!
//! The menu stays open while an agent works in the document, so the rows are looked up again after
//! every change: those that are no longer for the word they were made for go, and the rest stay.

use std::sync::{Arc, Weak};

use egui::Ui;
use serde_json::json;

use crate::WordApp;
use doc4me_doc::Pos;

/// What the rows were looked up for.
#[derive(Default)]
pub(crate) struct ContextRows {
    /// The document, its layout and the selection at the look-up: while the layout is the same, so are
    /// the text and its proofing marks.
    basis: Option<(u64, Weak<doc4me_layout::DocLayout>, doc4me_engine::Selection)>,
    /// The text of the paragraph the word is in: the same place in a paragraph that has changed may
    /// hold another occurrence of the word.
    text: Option<String>,
    /// Counts the times that rows went from an open menu. The ids of the menu's rows are made with it.
    pub(crate) ids: u64,
    /// One of the menu's rows had the keyboard when the menu was last shown.
    focused: bool,
}

/// Looks up the rows for the word at `click`, a place inside the selection, or else for the word at
/// the caret or the selected one.
pub(crate) fn look_up(app: &mut WordApp, click: Option<Pos>) {
    use doc4me_engine::cmd::review::thesaurus_word;
    let at = click.as_ref().map_or_else(|| json!({}), |p| json!({"pos": p}));
    app.canvas.context_issue = app.session.run("review.suggestions", &at).ok().filter(|v| !v.is_null());
    let word = match &click {
        // The word clicked, not the whole selection.
        Some(p) => thesaurus_word(&app.session, p)
            .and_then(|(a, b)| app.session.doc.para_at(&a)?.text.get(a.off..b.off).map(str::to_string))
            .map(|w| json!({"word": w})),
        None => Some(json!({})),
    };
    app.canvas.context_synonyms = word
        .and_then(|w| app.session.run("review.thesaurus", &w).ok())
        .and_then(|v| v.get("synonyms").cloned())
        .filter(|words| words.as_array().is_some_and(|words| !words.is_empty()));
    let layout = Arc::downgrade(&app.session.layout());
    let rows = &mut app.canvas.context_rows;
    rows.text = paragraph_text(&app.session, click.as_ref().unwrap_or(&app.session.sel.focus));
    rows.basis = Some((app.session.document_id(), layout, app.session.sel.clone()));
    app.canvas.context_click = click;
}

/// Looks up the rows for a right click, which landed at `inside` when that is in the selection.
pub(crate) fn look_up_clicked(app: &mut WordApp, inside: Option<Pos>) {
    let Some(at) = inside else { return look_up(app, None) };
    let s = &mut app.session;
    if s.selected_table_cells().is_some() {
        return look_up(app, None);
    }
    // An issue selected exactly, as F7 does, is what the menu is for, also when a longer one covers it.
    let (from, to) = s.sel.ordered();
    let issue = s.run("review.suggestions", &json!({})).unwrap_or_default();
    if issue["start"] == json!(from) && issue["end"] == json!(to) {
        return look_up(app, None);
    }
    // There is no word in a selection of spaces.
    let text = s.selected_text();
    if !text.is_empty() && text.chars().all(char::is_whitespace) {
        (app.canvas.context_issue, app.canvas.context_synonyms, app.canvas.context_click) = (None, None, None);
        app.canvas.context_rows.basis = None;
        return;
    }
    // The selection's end is also where the next word starts, as a double-click takes the spaces
    // after a word: a click there, or between those spaces, is for the selected text before it.
    if let Some((before, after)) = s.doc.para_at(&at).and_then(|para| para.text.split_at_checked(at.off))
        && (at == to || (before.ends_with(' ') && after.starts_with(' ')))
        && let Some((prev, _)) = before.char_indices().next_back()
    {
        let floor = if from.story == at.story && from.path == at.path { from.off } else { 0 };
        let word = before.get(..prev).filter(|_| before.ends_with(' ')).map(|b| b.trim_end_matches(' ').len().max(floor));
        return look_up(app, Some(Pos { off: word.unwrap_or(prev), ..at }));
    }
    look_up(app, Some(at));
}

/// What of a table is selected: the shortcut menu has other rows for each, as in Word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TablePick {
    /// The caret or text in one cell, or that one cell.
    Cell,
    /// Several cells, but not whole rows or columns.
    Cells,
    Rows,
    Columns,
    Table,
}

/// What of the table at the caret is selected; `None` outside a table.
pub(crate) fn table_pick(s: &doc4me_engine::Session) -> Option<TablePick> {
    if let Some(picked) = s.selected_table_cells()
        && let Some(table) = s.doc.table(picked.story, &picked.table)
    {
        let rows: std::collections::BTreeSet<usize> = picked.cells.iter().map(|cell| cell.0).collect();
        let every_row = rows.len() >= table.rows.len();
        let whole_rows = rows.iter().all(|&r| table.rows.get(r).is_some_and(|row| (0..row.cells.len()).all(|c| picked.cells.contains(&(r, c)))));
        return Some(match (picked.whole_table || every_row, picked.whole_table || whole_rows) {
            (true, true) => TablePick::Table,
            (true, false) => TablePick::Columns,
            (false, true) => TablePick::Rows,
            (false, false) if picked.cells.len() > 1 => TablePick::Cells,
            (false, false) => TablePick::Cell,
        });
    }
    let (table, row, col) = s.sel.focus.path.cell()?;
    // Text that runs from one cell into another of the same table.
    let across = s.sel.anchor.path.cell().is_some_and(|(t, r, c)| t == table && (r, c) != (row, col));
    Some(if across { TablePick::Cells } else { TablePick::Cell })
}

/// Whether a click at `at` is on what is selected: on one of the selected cells, or else between
/// the ends of the selected text.
pub(crate) fn on_selection(s: &doc4me_engine::Session, at: &Pos) -> bool {
    if let Some(picked) = s.selected_table_cells() {
        let cell = at.path.0.strip_prefix(picked.table.0.as_slice()).and_then(|rest| Some((*rest.first()? as usize, *rest.get(1)? as usize)));
        return at.story == picked.story && cell.is_some_and(|cell| picked.cells.contains(&cell));
    }
    let (from, to) = s.sel.ordered();
    !s.sel.is_collapsed() && from <= *at && *at <= to
}

fn paragraph_text(s: &doc4me_engine::Session, at: &Pos) -> Option<String> {
    s.doc.para_at(at).map(|para| para.text.to_string())
}

/// Before the open menu is shown: takes each row out that is no longer for the word it was looked
/// up for. The word or its mark has changed, its paragraph's text has, or the caret, which the rows
/// follow when no place was clicked, is in another word. An old row would change whatever is there.
pub(crate) fn refresh(app: &mut WordApp, ui: &Ui) {
    let Some((document, layout, sel)) = app.canvas.context_rows.basis.clone() else { return };
    let same_document = document == app.session.document_id();
    if same_document && layout.ptr_eq(&Arc::downgrade(&app.session.layout())) && sel == app.session.sel {
        return;
    }
    let before = (app.canvas.context_issue.take(), app.canvas.context_synonyms.take());
    let clicked = app.canvas.context_click.take();
    if same_document {
        // An issue has its place in it, but the same word elsewhere has the same synonyms.
        let word = |at| doc4me_engine::cmd::review::thesaurus_word(&app.session, at);
        let elsewhere = clicked.is_none() && word(&sel.focus) != word(&app.session.sel.focus);
        let replaced = paragraph_text(&app.session, clicked.as_ref().unwrap_or(&sel.focus)) != app.canvas.context_rows.text;
        look_up(app, clicked);
        app.canvas.context_issue.take_if(|now| replaced || before.0.as_ref() != Some(now));
        app.canvas.context_synonyms.take_if(|now| elsewhere || replaced || before.1.as_ref() != Some(now));
    } else {
        app.canvas.context_rows.basis = None;
    }
    if (&app.canvas.context_issue, &app.canvas.context_synonyms) != (&before.0, &before.1) {
        let rows = &mut app.canvas.context_rows;
        rows.ids = rows.ids.wrapping_add(1);
        // The keyboard was on a row, and all of them are new: the first one gets it.
        if std::mem::take(&mut rows.focused) {
            crate::ribbon_keys::focus_first_again(ui.ctx());
        }
    }
    ui.ctx().request_repaint();
}

/// After the menu is shown: whether one of its rows has the keyboard.
pub(crate) fn note_focus(app: &mut WordApp, ui: &Ui) {
    // Read without `read_response`, which can take the focus from the row (`widgets::place`).
    let focused = ui.memory(|m| m.focused());
    app.canvas.context_rows.focused =
        focused.is_some_and(|id| ui.ctx().viewport(|v| v.this_pass.widgets.get(id).is_some_and(|w| w.layer_id == ui.layer_id())));
}
