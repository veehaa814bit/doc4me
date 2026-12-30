//! Navigation › Headings: the document's outline as a tree. A heading with others under it has a
//! triangle that folds them away, and its right-click menu folds and unfolds all of them, changes
//! its level, selects it with what is under it or deletes it. What is folded here only changes the
//! pane; the page and the file stay as they are.

use doc4me_doc::{Path, Pos, StoryRef};
use egui::{Key, Modifiers, Ui, vec2};
use serde_json::json;

use crate::WordApp;
use crate::theme::{regular, semibold};

/// Width kept for the triangle in front of a heading.
const TRIANGLE: f32 = 16.0;

/// The headings folded in the pane.
#[derive(Default)]
pub(crate) struct NavTree {
    document: u64,
    /// The headings as the pane last listed them, each with whether it is folded.
    rows: Vec<(u8, String, bool)>,
}

struct Heading {
    path: Path,
    level: u8,
    text: String,
}

/// What a click, key or menu row asks for, by the heading's place in the list.
enum Act {
    Go(usize),
    Fold(usize, bool),
    /// Fold every heading from this level on (0-based): `u8::MAX` unfolds all.
    ShowLevels(u8),
    Run(usize, &'static str),
    Subtree(usize, bool),
}

impl NavTree {
    /// Follow the document: headings before and after an edit stay as they were, and one whose words
    /// or level changed does too. New headings are unfolded.
    fn follow(&mut self, document: u64, items: &[Heading]) {
        if self.document != document {
            *self = NavTree { document, rows: Vec::new() };
        }
        let same = |old: &(u8, String, bool), new: &Heading| old.0 == new.level && old.1 == new.text;
        if self.rows.len() == items.len() && self.rows.iter().zip(items).all(|(old, new)| same(old, new)) {
            return;
        }
        let head = self.rows.iter().zip(items).take_while(|(old, new)| same(old, new)).count();
        let most = self.rows.len().min(items.len()) - head;
        let tail = self.rows.iter().rev().zip(items.iter().rev()).take(most).take_while(|(old, new)| same(old, new)).count();
        let (before, after) = (self.rows.len(), items.len());
        let folded = |i: usize| {
            let old = if i < head || before == after { Some(i) } else { (i >= after - tail).then(|| i + before - after) };
            old.and_then(|o| self.rows.get(o)).is_some_and(|row| row.2)
        };
        self.rows = items.iter().enumerate().map(|(i, h)| (h.level, h.text.clone(), folded(i))).collect();
    }

    /// Whether other headings are under heading `i`.
    fn is_group(&self, i: usize) -> bool {
        matches!((self.rows.get(i), self.rows.get(i + 1)), (Some(a), Some(b)) if b.0 > a.0)
    }

    fn folded(&self, i: usize) -> bool {
        self.is_group(i) && self.rows.get(i).is_some_and(|row| row.2)
    }

    /// The headings that show: none under a folded one.
    fn shown(&self) -> Vec<usize> {
        let mut under: Option<u8> = None;
        let mut out = Vec::with_capacity(self.rows.len());
        for (i, (level, ..)) in self.rows.iter().enumerate() {
            if under.is_some_and(|fold| *level > fold) {
                continue;
            }
            under = self.folded(i).then_some(*level);
            out.push(i);
        }
        out
    }

    fn fold(&mut self, i: usize, folded: bool) {
        if let Some(row) = self.rows.get_mut(i) {
            row.2 = folded;
        }
    }

    fn show_levels(&mut self, last: u8) {
        self.rows.iter_mut().for_each(|row| row.2 = row.0 >= last);
    }
}

/// The body's headings in document order, numbered ones with the number the page shows.
fn headings(app: &mut WordApp) -> Vec<Heading> {
    let numbers: std::collections::HashMap<Path, String> = app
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
    let mut items = Vec::new();
    for path in app.session.doc.para_paths(StoryRef::Body) {
        let Some(p) = app.session.doc.para(StoryRef::Body, &path) else { continue };
        let rp = app.session.doc.styles.resolve_para(&p.props);
        let Some(level) = rp.outline_level else { continue };
        let text = p.plain_text().trim().to_string();
        if text.is_empty() || rp.style.starts_with("TOC") {
            continue;
        }
        let text = match numbers.get(&path) {
            Some(number) => format!("{number} {text}"),
            None => text,
        };
        items.push(Heading { path, level, text });
    }
    items
}

pub(crate) fn show(app: &mut WordApp, ui: &mut Ui) {
    let items = headings(app);
    if items.is_empty() {
        ui.label(egui::RichText::new(tl!("Create an interactive outline of your document.\n\nIt's a great way to keep track of where you are or quickly move your content around.\n\nTo get started, go to the Home tab and apply Heading styles to the headings in your document.")).weak());
        return;
    }
    app.nav_tree.follow(app.session.document_id(), &items);
    let shown = app.nav_tree.shown();
    // The caret's heading, or the folded one it is under.
    let caret = app.session.sel.focus.path.clone();
    let current = shown.iter().rev().copied().find(|i| items.get(*i).is_some_and(|h| h.path <= caret));
    let tree = (0..items.len()).any(|i| app.nav_tree.is_group(i));
    let mut act = None;
    for i in shown {
        let Some(heading) = items.get(i) else { continue };
        let group = app.nav_tree.is_group(i).then(|| !app.nav_tree.folded(i));
        let (row, toggled) = row(ui, heading.level, &heading.text, current == Some(i), tree.then_some(group));
        if toggled {
            act = Some(Act::Fold(i, group == Some(true)));
        } else if row.clicked() {
            act = Some(Act::Go(i));
        }
        if row.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(row.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
            let (left, right) =
                ui.input_mut(|input| (input.consume_key(Modifiers::NONE, Key::ArrowLeft), input.consume_key(Modifiers::NONE, Key::ArrowRight)));
            // In a mirrored window what is under a heading is to its left.
            let (left, right) = if crate::rtl::on() { (right, left) } else { (left, right) };
            if (left && group == Some(true)) || (right && group == Some(false)) {
                act = Some(Act::Fold(i, left));
            }
        }
        row.context_menu(crate::rtl::inside(|ui| {
            if let Some(chosen) = menu(ui, i, group, tree, heading.path.0.len() == 1) {
                act = Some(chosen);
                ui.close();
            }
        }));
    }
    if let Some(act) = act {
        run(app, &items, act);
    }
}

/// A heading's right-click menu; `top`: it is a paragraph of the body itself, not of a table.
fn menu(ui: &mut Ui, i: usize, group: Option<bool>, tree: bool, top: bool) -> Option<Act> {
    let mut act = None;
    let mut item = |ui: &mut Ui, on: bool, label: &str, chosen: Act| {
        let row = ui.add_enabled(on, egui::Button::new(label));
        crate::widgets::say_menu_item(&row, label, None);
        if row.clicked() {
            act = Some(chosen);
        }
    };
    item(ui, true, tl!("Promote"), Act::Run(i, "outline.promote"));
    item(ui, true, tl!("Demote"), Act::Run(i, "outline.demote"));
    ui.separator();
    item(ui, top, tl!("Select Heading and Content"), Act::Subtree(i, false));
    item(ui, top, tl!("Delete"), Act::Subtree(i, true));
    ui.separator();
    match group {
        Some(true) => item(ui, true, tl!("Collapse"), Act::Fold(i, true)),
        _ => item(ui, group.is_some(), tl!("Expand"), Act::Fold(i, false)),
    }
    item(ui, tree, tl!("Expand All"), Act::ShowLevels(u8::MAX));
    item(ui, tree, tl!("Collapse All"), Act::ShowLevels(0));
    crate::ribbon_keys::sub_menu(ui, tl!("Show Heading Levels"), |ui| {
        const LEVELS: [&str; 9] = [
            "Show Level 1",
            "Show Level 2",
            "Show Level 3",
            "Show Level 4",
            "Show Level 5",
            "Show Level 6",
            "Show Level 7",
            "Show Level 8",
            "Show Level 9",
        ];
        for (last, label) in (0..).zip(LEVELS) {
            item(ui, true, tl!(label), Act::ShowLevels(last));
        }
        item(ui, true, tl!("Show All Levels"), Act::ShowLevels(u8::MAX));
    });
    act
}

fn run(app: &mut WordApp, items: &[Heading], act: Act) {
    let go = |app: &mut WordApp, i: usize| {
        let Some(heading) = items.get(i) else { return false };
        app.run("caret.set", json!({"pos": Pos { story: StoryRef::Body, path: heading.path.clone(), off: 0 }})).is_ok()
    };
    match act {
        Act::Fold(i, folded) => app.nav_tree.fold(i, folded),
        Act::ShowLevels(last) => app.nav_tree.show_levels(last),
        Act::Go(i) => {
            go(app, i);
            // Align the chosen heading's page immediately against this pane, rather than the
            // indeterminate minimum movement from scroll_to_rect.
            app.canvas.nav_to_caret = true;
            app.canvas.scroll_to_caret = false;
            app.canvas.want_focus = true;
        }
        Act::Run(i, command) => {
            if go(app, i) {
                let _ = app.run(command, json!({}));
            }
        }
        Act::Subtree(i, delete) => {
            let Some(block) = items.get(i).and_then(|h| h.path.0.first()) else { return };
            if app.run("outline.selectSubtree", json!({"block": block})).is_ok() && delete {
                // Up to the paragraph after it, so that no empty heading is left.
                let sel = app.session.sel.clone();
                let next = sel.focus.path.0.first().and_then(|last| last.checked_add(1)).map(|next| Pos::body(next as usize, 0));
                let whole = next.filter(|next| app.session.doc.para_at(next).is_some());
                let selected = whole.is_none_or(|next| app.run("select.range", json!({"anchor": sel.anchor, "focus": next})).is_ok());
                if selected {
                    let _ = app.run("text.delete", json!({}));
                }
            }
            app.canvas.want_focus = true;
        }
    }
}

/// One heading, kept to the pane's width so that long document text can't enlarge the pane: the
/// whole heading shows on hover. The text keeps to the left (the trailing `grow` atom takes the
/// spare width), so the levels' indents line up. `group`: room for a triangle and, for a heading
/// with others under it, whether they show. Returns the row and whether its triangle was clicked.
pub(crate) fn row(ui: &mut Ui, level: u8, text: &str, selected: bool, group: Option<Option<bool>>) -> (egui::Response, bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(f32::from(level) * 14.0);
        let height = ui.spacing().interact_size.y;
        let mut toggled = false;
        match group {
            Some(Some(open)) => {
                let (_, triangle) = ui.allocate_exact_size(vec2(TRIANGLE, height), egui::Sense::click());
                // Not a stop of Tab: Left and Right on the heading do the same.
                // The click area is as tall as the row; the triangle itself keeps its shape.
                let icon = triangle.clone().with_new_rect(egui::Rect::from_center_size(triangle.rect.center(), egui::Vec2::splat(12.0)));
                egui::collapsing_header::paint_default_icon(ui, if open { 1.0 } else { 0.0 }, &icon);
                let what = if open { tl!("Collapse") } else { tl!("Expand") };
                triangle.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{what} {text}")));
                toggled = triangle.on_hover_text(what).clicked();
            }
            Some(None) => ui.add_space(TRIANGLE),
            None => {}
        }
        let label = egui::RichText::new(text).font(if level == 0 { semibold(12.5) } else { regular(12.5) });
        let button = if crate::rtl::on() {
            egui::Button::selectable(selected, (egui::Atom::grow(), label))
        } else {
            egui::Button::selectable(selected, (label, egui::Atom::grow()))
        };
        let button = button.truncate();
        let row = ui.add_sized(vec2(ui.available_width(), height), button).on_hover_text(text);
        ui.ctx().accesskit_node_builder(row.id, |node| {
            node.set_level(usize::from(level) + 1);
            if let Some(Some(open)) = group {
                node.set_expanded(open);
            }
        });
        (row, toggled)
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window_app::{body_text, harness};
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    fn list(items: &[(u8, &str)]) -> Vec<Heading> {
        items.iter().enumerate().map(|(i, (level, text))| Heading { path: Path::top(i), level: *level, text: (*text).into() }).collect()
    }

    #[test]
    fn folding_hides_what_is_under_a_heading_and_follows_edits() {
        let mut tree = NavTree::default();
        let one = [(0, "One"), (1, "One a"), (2, "Deep"), (1, "One b"), (0, "Two"), (1, "Two a")];
        tree.follow(1, &list(&one));
        assert_eq!(tree.shown(), [0, 1, 2, 3, 4, 5]);
        assert_eq!((0..6).filter(|i| tree.is_group(*i)).collect::<Vec<_>>(), [0, 1, 4]);
        tree.fold(4, true);
        tree.fold(1, true);
        assert_eq!(tree.shown(), [0, 1, 3, 4]);
        // Folding the one above keeps the one inside folded for later.
        tree.fold(0, true);
        assert_eq!(tree.shown(), [0, 4]);
        tree.fold(0, false);
        // Words typed in a heading, a heading added in front and one taken away: the others keep their state.
        tree.follow(1, &list(&[(0, "One"), (1, "One a!"), (2, "Deep"), (1, "One b"), (0, "Two"), (1, "Two a")]));
        assert_eq!(tree.shown(), [0, 1, 3, 4]);
        tree.follow(1, &list(&[(0, "New"), (0, "One"), (1, "One a!"), (2, "Deep"), (1, "One b"), (0, "Two"), (1, "Two a")]));
        assert_eq!(tree.shown(), [0, 1, 2, 4, 5]);
        tree.follow(1, &list(&[(0, "Two"), (1, "Two a")]));
        assert_eq!(tree.shown(), [0]);
        tree.follow(1, &[]);
        assert!(tree.shown().is_empty());
        // Another document starts unfolded.
        tree.follow(1, &list(&one));
        tree.show_levels(0);
        assert_eq!(tree.shown(), [0, 4]);
        tree.show_levels(1);
        assert_eq!(tree.shown(), [0, 1, 3, 4, 5]);
        tree.follow(2, &list(&one));
        assert_eq!(tree.shown(), [0, 1, 2, 3, 4, 5]);
    }

    fn pane() -> egui_kittest::Harness<'static, WordApp> {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Clay\nWheel\nText\nGlaze")), Default::default());
        a.ui.language = "en".into();
        for (block, level) in [(0, 1), (1, 2), (3, 1)] {
            a.run("caret.set", json!({"pos": Pos::body(block, 0)})).unwrap();
            a.run("outline.level", json!({"level": level})).unwrap();
        }
        a.run("view.navigationPane", json!({"value": true})).unwrap();
        a.ui.nav_tab = "headings".into();
        let mut h = harness(a);
        h.run_steps(4);
        h
    }

    fn headings_shown(h: &egui_kittest::Harness<'static, WordApp>) -> Vec<&'static str> {
        ["Clay", "Wheel", "Glaze"].into_iter().filter(|name| h.query_by_label(name).is_some()).collect()
    }

    #[test]
    fn the_triangle_and_the_arrow_keys_fold_a_heading() {
        let mut h = pane();
        assert_eq!(headings_shown(&h), ["Clay", "Wheel", "Glaze"]);
        assert_eq!(h.get_by_label("Clay").accesskit_node().data().is_expanded(), Some(true));
        assert_eq!(h.get_by_label("Glaze").accesskit_node().data().is_expanded(), None, "nothing is under it");
        // The caret is in a heading that folds away: the one it is under is marked for it.
        h.state_mut().run("caret.set", json!({"pos": Pos::body(1, 0)})).unwrap();
        h.get_by_label("Collapse Clay").click();
        h.run_steps(3);
        assert_eq!(headings_shown(&h), ["Clay", "Glaze"]);
        assert_eq!(h.state().session.sel.focus.path, Path::top(1), "folding leaves the caret");
        assert_eq!(h.get_by_label("Clay").accesskit_node().toggled(), Some(egui::accesskit::Toggled::True));
        h.get_by_label("Clay").focus();
        h.run_steps(2);
        h.key_press(Key::ArrowRight);
        h.run_steps(3);
        assert_eq!(headings_shown(&h), ["Clay", "Wheel", "Glaze"]);
        h.key_press(Key::ArrowLeft);
        h.run_steps(3);
        assert_eq!(headings_shown(&h), ["Clay", "Glaze"]);
        h.get_by_label("Glaze").click();
        h.run_steps(3);
        assert_eq!(h.state().session.sel.focus.path, Path::top(3));
    }

    fn choose(h: &mut egui_kittest::Harness<'static, WordApp>, heading: &str, item: &str) {
        h.get_by_label(heading).click_secondary();
        h.run_steps(3);
        h.get_by_label(item).click();
        h.run_steps(4);
    }

    #[test]
    fn the_menu_folds_all_and_works_on_the_heading_with_what_is_under_it() {
        let mut h = pane();
        choose(&mut h, "Glaze", "Collapse All");
        assert_eq!(headings_shown(&h), ["Clay", "Glaze"]);
        choose(&mut h, "Glaze", "Expand All");
        assert_eq!(headings_shown(&h), ["Clay", "Wheel", "Glaze"]);
        choose(&mut h, "Glaze", "Demote");
        let level = |h: &egui_kittest::Harness<'static, WordApp>, block: usize| {
            let doc = &h.state().session.doc;
            doc.para(StoryRef::Body, &Path::top(block)).and_then(|p| doc.styles.resolve_para(&p.props).outline_level)
        };
        assert_eq!(level(&h, 3), Some(1));
        choose(&mut h, "Wheel", "Delete");
        assert_eq!(body_text(h.state()), "Clay\nGlaze", "the heading goes with the text under it");
        assert_eq!((level(&h, 0), level(&h, 1)), (Some(0), Some(1)), "the headings around it keep their levels");
        h.state_mut().run("edit.undo", json!({})).unwrap();
        assert_eq!(body_text(h.state()), "Clay\nWheel\nText\nGlaze");
        choose(&mut h, "Clay", "Select Heading and Content");
        assert_eq!(h.state().session.selected_text(), "Clay\nWheel\nText\nGlaze");
    }
}
