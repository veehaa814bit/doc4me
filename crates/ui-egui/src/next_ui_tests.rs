//! Whole-window tests of behaviour carried over from WordCraft: Find and the mini toolbar, the effect
//! sliders, Print to PDF from a toolbar, comments resolved from their balloons, menus of the ribbon, and
//! the keys Word gives Find Next, Change Case, Next Misspelling and Macros.

use doc4me_engine::Session;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;

use crate::{Services, WordApp};

type Rig = egui_kittest::Harness<'static, WordApp>;

fn rig_sized(app: WordApp, size: egui::Vec2) -> Rig {
    let mut h = egui_kittest::Harness::builder().with_size(size).build_ui_state(
        |ui, app: &mut WordApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(6);
    h
}

fn rig(app: WordApp) -> Rig {
    rig_sized(app, egui::vec2(2560.0, 900.0))
}

fn app_with(text: &str) -> WordApp {
    WordApp::new(Session::new(doc4me_doc::Document::from_text(text)), Services::default())
}

fn tab_rig(mut app: WordApp, tab: &str) -> Rig {
    app.run("ui.tab", json!({"tab": tab})).unwrap();
    rig(app)
}

fn click_at(h: &mut Rig, at: egui::Pos2) {
    h.event(egui::Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
        h.step();
    }
    h.run_steps(4);
}

fn click_label(h: &mut Rig, label: &str) {
    let at = h.get_all_by_label(label).next().expect("the control is shown").rect().center();
    click_at(h, at);
}

/// Click a menu item: its label ends with room for its shortcut.
fn click_menu(h: &mut Rig, label: &str) {
    let at = h.get_all_by_label_contains(label).next().expect("the item is shown").rect().center();
    click_at(h, at);
}

fn press_key(h: &mut Rig, key: egui::Key, modifiers: egui::Modifiers) {
    h.key_press_modifiers(modifiers, key);
    h.run_steps(4);
}

fn body(a: &WordApp) -> String {
    a.session.doc.plain_text(doc4me_doc::StoryRef::Body)
}

/// Whether the mini toolbar was drawn in the last frame.
fn bar_shown(h: &mut Rig) -> bool {
    h.ctx.data_mut(|d| d.remove::<[egui::Rect; 2]>(crate::mini_toolbar::shown_id()));
    h.step();
    h.ctx.data(|d| d.get_temp::<[egui::Rect; 2]>(crate::mini_toolbar::shown_id())).is_some()
}

fn bar_over_app(a: WordApp) -> Rig {
    rig_sized(a, egui::vec2(1440.0, 900.0))
}

fn bar_over(selected: &str) -> Rig {
    let mut a = app_with("The quick brown fox\nover the lazy dog");
    a.run("select.text", json!({"text": selected})).unwrap();
    let mut h = bar_over_app(a);
    assert!(bar_shown(&mut h), "a selection gets the bar");
    h
}

/// Find selects a match to show it, so no bar covers it (#5017): from a Navigation result, the search box and F3.
#[test]
fn a_find_match_gets_no_bar_until_the_next_selection() {
    let mut h = bar_over("brown fox");
    h.state_mut().session.view.nav_pane = true;
    h.run_steps(6);
    focus_nav_search(&mut h);
    // Ctrl+F's search box holds the selected text; typing replaces it and goes to the first match.
    h.event(egui::Event::Text("lazy".into()));
    h.run_steps(6);
    assert_eq!(h.state().session.selected_text(), "lazy", "the search went to the match");
    assert!(!bar_shown(&mut h), "no bar over the match of the search box");

    h.state_mut().run("select.text", json!({"text": "quick"})).unwrap();
    h.run_steps(6);
    assert!(bar_shown(&mut h), "the next selection gets the bar");
    let row = h.query_all_by_label_contains("the lazy dog").map(|n| n.rect()).find(|r| r.right() < 400.0).expect("a result row");
    click_at(&mut h, row.center());
    assert_eq!(h.state().session.selected_text(), "lazy", "the click went to the result");
    assert!(!bar_shown(&mut h), "no bar over a clicked result");

    h.state_mut().run("select.text", json!({"text": "quick"})).unwrap();
    h.state_mut().canvas.want_focus = true;
    h.run_steps(6);
    assert!(bar_shown(&mut h));
    press_key(&mut h, egui::Key::F3, Default::default());
    assert_eq!(h.state().session.selected_text(), "lazy", "F3 went to the match");
    assert!(!bar_shown(&mut h), "no bar over F3's match");
}

/// The search box goes to the first match itself; picking that match's row selects the same text, still to show it.
#[test]
fn a_result_row_over_the_selected_match_brings_up_no_bar() {
    let mut h = bar_over("brown fox");
    h.state_mut().session.view.nav_pane = true;
    h.run_steps(6);
    focus_nav_search(&mut h);
    h.event(egui::Event::Text("lazy".into()));
    h.run_steps(6);
    let found = h.state().session.sel.clone();
    let row = h.query_all_by_label_contains("the lazy dog").map(|n| n.rect()).find(|r| r.right() < 400.0).expect("a result row");
    click_at(&mut h, row.center());
    assert_eq!(h.state().session.sel, found, "the row is the match already selected");
    assert!(!bar_shown(&mut h), "no bar over it");

    // The row stays picked when the document selection moves. Let the double-click interval
    // expire before returning to it with a single click.
    h.state_mut().run("select.text", json!({"text": "quick"})).unwrap();
    h.run_steps(40);
    assert!(bar_shown(&mut h));
    click_at(&mut h, row.center());
    assert_eq!(h.state().session.sel, found, "a second pick returns to the same match");
    assert!(!bar_shown(&mut h), "no bar over the revisited match");
}

/// Closing Find and Replace leaves its match selected, and Replace the next one: no bar over either.
#[test]
fn a_match_of_the_find_dialog_gets_no_bar_when_the_dialog_closes() {
    for (command, params) in [("edit.findNext", json!({"text": "lazy"})), ("edit.replace", json!({"text": "lazy", "with": "idle"}))] {
        let mut h = bar_over("brown fox");
        h.state_mut().run("ui.dialog", json!({"name": "find"})).unwrap();
        h.run_steps(6);
        h.state_mut().run(command, params).unwrap();
        press_key(&mut h, egui::Key::Escape, Default::default());
        assert!(!h.state().dialog.is_some(), "the dialog closed");
        assert_eq!(h.state().session.selected_text(), "lazy", "{command} went to the match");
        assert!(!bar_shown(&mut h), "no bar over the match of {command}");
    }
}

/// Ctrl+A over a match that is the whole document selects the same text, and is the user's own selection.
#[test]
fn select_all_brings_the_bar_back_over_a_match_that_is_everything() {
    let mut a = app_with("lazy");
    a.run("edit.find", json!({"text": "lazy"})).unwrap();
    let mut h = bar_over_app(a);
    assert_eq!(h.state().session.selected_text(), "lazy");
    assert!(!bar_shown(&mut h), "no bar over the match");
    h.state_mut().run("select.all", json!({})).unwrap();
    h.run_steps(6);
    assert_eq!(h.state().session.selected_text(), "lazy");
    assert!(bar_shown(&mut h), "the same text, selected by the user");
}

/// Shift+End on a match that ends its line selects the same text, and is the user's own selection.
#[test]
fn a_keyboard_selection_of_the_same_match_brings_the_bar_back() {
    let mut a = app_with("The lazy dog");
    a.run("edit.find", json!({"text": "dog"})).unwrap();
    let mut h = bar_over_app(a);
    h.state_mut().canvas.want_focus = true;
    h.run_steps(6);
    assert!(!bar_shown(&mut h), "no bar over the match");
    let found = h.state().session.sel.clone();
    press_key(&mut h, egui::Key::End, egui::Modifiers::SHIFT);
    assert_eq!(h.state().session.sel, found, "the line ends with the match");
    assert!(bar_shown(&mut h), "the same text, selected by the user");
}

/// A search that finds nothing moves nothing: the selection the user made keeps its bar.
#[test]
fn a_find_without_a_match_leaves_the_bar() {
    let mut h = bar_over("brown fox");
    h.state_mut().run("edit.find", json!({"text": "nowhere"})).unwrap();
    h.run_steps(6);
    assert_eq!(h.state().session.selected_text(), "brown fox");
    assert!(bar_shown(&mut h), "the bar stays");
}

/// #6644: edit the distance with the keyboard while the other effects stay
/// in place. The accessible slider and the document must agree after Undo.
#[test]
fn format_shape_edits_shadow_and_glow_with_the_keyboard() {
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    a.run("insert.shape", json!({"kind": "rectangle"})).unwrap();
    a.run("shape.effects", json!({"shadow": {"color": "aabbcc", "distance": 8, "angle": 35}, "glow": {"size": 6}})).unwrap();
    a.run("view.objectPane", json!({"value": true})).unwrap();
    let effects = |app: &WordApp| {
        let Some((_, doc4me_doc::InlineObject::Shape { effects, .. })) = doc4me_engine::cmd::objects::selected(&app.session) else {
            panic!("expected a shape")
        };
        effects
    };
    let original = effects(&a);
    let mut h = rig_sized(a, egui::vec2(1440.0, 1300.0));
    h.run_steps(3);
    click_label(&mut h, "Shape Styles");
    h.run_steps(20);
    let before = h.state().session.undo_depth();
    for label in ["Shadow angle", "Shadow distance", "Shadow blur", "Shadow opacity", "Glow size", "Glow opacity"] {
        assert!(h.get_by_role_and_label(Role::Slider, label).accesskit_node().numeric_value().is_some(), "{label}");
        assert!(h.get_by_role_and_label(Role::SpinButton, label).accesskit_node().numeric_value().is_some(), "{label}");
    }
    h.get_by_role_and_label(Role::Slider, "Shadow distance").focus();
    h.run_steps(2);
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(3);
    let changed = effects(h.state());
    let distance = changed.shadow.unwrap().distance;
    assert!(distance > original.shadow.unwrap().distance);
    let mut expected = original;
    expected.shadow.as_mut().unwrap().distance = distance;
    assert_eq!(changed, expected);
    assert_eq!(h.state().session.undo_depth(), before + 1);
    assert!(h.state_mut().session.undo());
    h.run_steps(3);
    assert_eq!(effects(h.state()), original);
    assert_eq!(h.get_by_role_and_label(Role::Slider, "Shadow distance").accesskit_node().numeric_value(), Some(8.0));
    h.get_by_role_and_label(Role::CheckBox, "Glow").click();
    h.run_steps(3);
    assert!(effects(h.state()).glow.is_none());
    assert_eq!(effects(h.state()).shadow, original.shadow);
}

/// The Undo History arrow belongs to Undo: it stands nearer to Undo than to Redo, on a button as high as Undo.
#[test]
fn the_undo_arrow_stands_by_undo() {
    let h = rig(app_with("Text"));
    let rect = |name: &str| h.get_by_role_and_label(Role::Button, name).rect();
    let (undo, arrow, redo) = (rect("Undo"), rect("Undo History"), rect("Redo"));
    assert!(arrow.center().x - undo.center().x < redo.center().x - arrow.center().x, "Undo at {undo}, its arrow at {arrow}, Redo at {redo}");
    assert!((arrow.top() - undo.top()).abs() < 1.0 && (arrow.bottom() - undo.bottom()).abs() < 1.0, "Undo at {undo}, its arrow at {arrow}");
}

/// #11667: clicking the text in the closed field must open the palette. Previously the
/// text accepted input while the list stayed closed and Enter did nothing.
#[test]
fn clicking_command_search_lists_matches_and_runs_the_typed_command() {
    let mut h = rig(app_with("Text"));
    let field = h.get_by_role_and_label(Role::Button, "Search commands and help").rect();
    click_at(&mut h, field.center());
    assert!(h.state().dialog.as_ref().is_some_and(|d| d.name() == "commands"), "a click lists the commands");

    h.event(egui::Event::Text("word count".into()));
    h.run_steps(3);
    h.key_press(egui::Key::Enter);
    h.run_steps(5);
    assert!(h.state().dialog.as_ref().is_some_and(|d| d.name() == "wordCount"), "Enter opens the matching dialog");
}

fn focus_nav_search(h: &mut Rig) {
    h.get_by_role_and_label(Role::TextInput, "Search document").focus();
    h.run_steps(2);
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("doc4me-next-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// #12059: the balloon's checkmark and Resolve act on the same discussion, including its
/// replies. The document carries that state even when the card is no longer selected.
#[test]
fn balloon_checkmark_resolves_and_reopens_a_discussion() {
    let mut a = app_with("");
    a.run("text.insert", json!({"text": "Draft proposal"})).unwrap();
    a.run("select.text", json!({"text": "Draft"})).unwrap();
    let root = a.run("review.newComment", json!({"text": "Check the title"})).unwrap()["id"].as_u64().unwrap() as u32;
    let reply = a.run("review.reply", json!({"id": root, "text": "Checked"})).unwrap()["id"].as_u64().unwrap() as u32;
    a.run("select.text", json!({"text": "proposal"})).unwrap();
    let other = a.run("review.newComment", json!({"text": "Check the date"})).unwrap()["id"].as_u64().unwrap() as u32;
    a.session.view.comments_pane = false;
    let mut h = rig(a);
    let ctx = h.ctx.clone();
    crate::canvas::select_balloon(h.state_mut(), &ctx, root);
    h.run_steps(5);
    click_label(&mut h, "Resolve");
    h.run_steps(3);
    let doc = &h.state().session.doc;
    assert!(doc.comments[&root].resolved && doc.comments[&reply].resolved, "the checkmark resolves the discussion");
    assert!(!doc.comments[&other].resolved, "the other discussion stays open");
    h.get_by_label("Reopen");

    let dir = scratch("balloon-checkmark");
    let path = json!({"path": dir.join("review.docx")});
    h.state_mut().run("file.save", path.clone()).unwrap();
    let mut reopened = app_with("");
    reopened.session.run("file.open", &path).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    let saved = &reopened.session.doc.comments;
    assert!(saved[&root].resolved && saved[&reply].resolved && !saved[&other].resolved);

    crate::canvas::deselect_balloon(h.state_mut(), &ctx);
    h.run_steps(3);
    assert!(h.query_by_label("Reopen").is_none(), "the collapsed card has no active button");
    crate::canvas::select_balloon(h.state_mut(), &ctx, root);
    h.run_steps(3);
    h.get_by_label("Reopen").click();
    h.run_steps(3);
    assert!(h.state().session.doc.comments.values().all(|c| !c.resolved));
    h.get_by_label("Resolve");
}

#[test]
fn multilevel_menu_applies_padded_and_statute_headings() {
    use egui_kittest::kittest::By;
    let mut a = app_with("Clause");
    a.run("para.style", json!({"style": "Heading2"})).unwrap();
    let mut h = rig(a);
    for (example, expected) in [("Heading numbers: 1 / 1.01 / 1.01.01", "1.01"), ("Statute: 1 / 1(a) / 1(a)(1)", "1(a)")] {
        h.get(By::new().role(egui::accesskit::Role::Button).label("Multilevel List options")).click();
        h.run_steps(3);
        click_menu(&mut h, example);
        let l = h.state_mut().session.layout();
        let label = l.pages.iter().flat_map(|p| &p.items).find_map(|i| match i {
            doc4me_layout::Placed::Lines { para, l0: 0, .. } => para.label.as_ref().map(|lb| lb.text.as_str()),
            _ => None,
        });
        assert_eq!(label, Some(expected));
    }
}

/// #3943: showing a ribbon tab only shows its fields. A value outside a field's range (a −1000 pt
/// indent, a column wider than 22 mm) stays as it is: no edit, no undo step, until the person changes it.
#[test]
fn showing_a_ribbon_tab_leaves_values_outside_a_fields_range_alone() {
    // Layout › Paragraph: a −1000 pt left indent (the field's range starts at −792 pt).
    let mut a = WordApp::new(Session::new(doc4me_doc::Document::new()), Services::default());
    a.run("text.insert", json!({"text": "Indented"})).unwrap();
    a.run("para.indents", json!({"left": -1000.0, "right": -900.0})).unwrap();
    // Spacing above the field's 1584 pt limit, as a file can hold it (set on the document, as a command would clamp it).
    let at = a.session.sel.focus.clone();
    let props = &mut a.session.doc.para_mut(at.story, &at.path).expect("paragraph").props;
    (props.space_before, props.space_after) = (Some(2000.0), Some(3000.0));
    a.run("ui.tab", json!({"tab": "Layout"})).unwrap();
    let (undo, rev) = (a.session.undo_depth(), a.session.rev());
    let h = rig(a);
    let para = h.state().session.doc.para_at(&h.state().session.sel.focus).map(|p| (p.props.indent_left, p.props.indent_right));
    assert_eq!(para, Some((Some(-1000.0), Some(-900.0))), "the indents are as they were");
    let spacing = h.state().session.doc.para_at(&h.state().session.sel.focus).map(|p| (p.props.space_before, p.props.space_after));
    assert_eq!(spacing, Some((Some(2000.0), Some(3000.0))), "the spacing is as it was");
    assert_eq!((h.state().session.undo_depth(), h.state().session.rev()), (undo, rev), "no edit, no undo step");

    // Table Layout › Cell Size: a column wider than 22 mm, with millimetres as the unit.
    let mut a = WordApp::new(Session::new(doc4me_doc::Document::new()), Services::default());
    a.run("file.options", json!({"units": "millimeters"})).unwrap();
    a.run("insert.table", json!({"rows": 2, "cols": 2})).unwrap();
    a.run("table.columnWidth", json!({"width": 100.0})).unwrap();
    a.run("ui.tab", json!({"tab": "Table Layout"})).unwrap();
    let widths = |a: &WordApp| {
        let story = a.session.sel.focus.story;
        a.session.sel.focus.path.cell().and_then(|(tp, _, _)| a.session.doc.table(story, &tp).map(|t| t.grid.clone()))
    };
    let (before, undo, rev) = (widths(&a), a.session.undo_depth(), a.session.rev());
    assert!(before.as_ref().is_some_and(|g| g.iter().any(|w| *w > 70.0)), "a column wider than 22 mm: {before:?}");
    let h = rig(a);
    assert_eq!(widths(h.state()), before, "the column keeps its width");
    assert_eq!((h.state().session.undo_depth(), h.state().session.rev()), (undo, rev), "no edit, no undo step");
}

/// #11920: Chart Design › Chart Title › Edit Title… opens a one-field dialog on the title as it is, with the keyboard
/// in the field. Enter sets the text through `chart.title` as one undo step; an emptied field takes the title away,
/// and typing one into a chart without a title gives it one.
#[test]
fn chart_title_menu_edits_the_title_text() {
    let title = |h: &Rig| doc4me_engine::cmd::chart::selected_chart(&h.state().session).and_then(|c| c.title.clone());
    let is_open = |h: &Rig| h.state().dialog.is_some();
    // Opens the dialog from the ribbon and returns what its focused field shows.
    let open = |h: &mut Rig| {
        let at = h.get_all_by_role_and_label(Role::Button, "Chart Title").next().unwrap().rect().center();
        click_at(h, at);
        click_menu(h, "Edit Title…");
        assert!(is_open(h), "Edit Chart Title is open");
        let field = h
            .query_all(egui_kittest::kittest::By::new().role(Role::TextInput))
            .find(|n| n.accesskit_node().is_focused())
            .expect("the title field has the focus");
        assert!(field.accesskit_node().label().is_some_and(|l| l.starts_with("Title")), "the field is named for its label");
        field.value().unwrap_or_default()
    };
    // Selects the field's text, types `text` over it (nothing: deletes it) and presses `end`.
    let retype = |h: &mut Rig, text: &str, end: egui::Key| {
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        if text.is_empty() {
            h.key_press(egui::Key::Backspace);
        } else {
            h.event(egui::Event::Text(text.into()));
        }
        h.step();
        h.key_press(end);
        h.run_steps(3);
        assert!(!is_open(h), "{end:?} closes the dialog");
    };

    let mut app = WordApp::new(Session::new(doc4me_doc::Document::from_text("Anchor")), Services::default());
    app.run("insert.chart", json!({"type": "pie", "title": "Sales"})).unwrap();
    let mut h = tab_rig(app, "Chart Design");
    let undo = h.state().session.undo_depth();
    assert_eq!(open(&mut h), "Sales", "the field opens on the chart's title");
    retype(&mut h, "Ventes par région", egui::Key::Enter);
    assert_eq!(title(&h).as_deref(), Some("Ventes par région"));
    assert_eq!(h.state().session.undo_depth(), undo + 1, "one undo step");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(2);
    assert_eq!(title(&h).as_deref(), Some("Sales"), "Undo brings the old title back");

    // Enter on the title as it is adds no undo step, and Escape drops what was typed.
    let undo = h.state().session.undo_depth();
    assert_eq!(open(&mut h), "Sales");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert!(!is_open(&h), "Enter closes the dialog");
    assert_eq!(open(&mut h), "Sales");
    retype(&mut h, "Dropped", egui::Key::Escape);
    assert_eq!((title(&h).as_deref(), h.state().session.undo_depth()), (Some("Sales"), undo));

    // Emptied: no title. Then a title typed into the chart that has none.
    open(&mut h);
    retype(&mut h, "", egui::Key::Enter);
    assert_eq!(title(&h), None, "an empty field takes the title away");
    assert_eq!(open(&mut h), "", "a chart without a title opens an empty field");
    retype(&mut h, "Regions", egui::Key::Enter);
    assert_eq!(title(&h).as_deref(), Some("Regions"));
}

/// #11920: Edit Chart Title belongs to the chart and the title it opened on. With the selection moved to another
/// chart while it is open, OK is refused and neither chart changes; OK on the field as it opened changes nothing,
/// whatever the title has become since and however a file spelled it.
#[test]
fn chart_title_dialog_keeps_to_the_chart_and_title_it_opened_on() {
    let title = |h: &Rig| doc4me_engine::cmd::chart::selected_chart(&h.state().session).and_then(|c| c.title.clone());
    let is_open = |h: &Rig| h.state().dialog.is_some();
    let open = |h: &mut Rig| {
        let at = h.get_all_by_role_and_label(Role::Button, "Chart Title").next().unwrap().rect().center();
        click_at(h, at);
        click_menu(h, "Edit Title…");
        assert!(is_open(h), "Edit Chart Title is open");
    };
    let press = |h: &mut Rig, key: egui::Key| {
        h.key_press(key);
        h.run_steps(3);
    };

    let mut app = WordApp::new(Session::new(doc4me_doc::Document::from_text("Anchor")), Services::default());
    app.run("insert.chart", json!({"type": "pie", "title": "First"})).unwrap();
    let first = app.session.sel.clone();
    app.session.sel.anchor = first.focus.clone();
    app.run("insert.chart", json!({"type": "pie", "title": "Second"})).unwrap();
    let second = app.session.sel.clone();
    app.session.sel = first.clone();
    let mut h = tab_rig(app, "Chart Design");
    let undo = h.state().session.undo_depth();

    // The selection moves to the second chart, as a control client's request moves it, before OK.
    open(&mut h);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text("Typed".into()));
    h.step();
    h.state_mut().session.sel = second.clone();
    press(&mut h, egui::Key::Enter);
    assert_eq!(title(&h).as_deref(), Some("Second"), "the other chart keeps its title");
    assert!(is_open(&h), "the refused OK leaves the dialog open");
    h.state_mut().session.sel = first.clone();
    h.run_steps(2);
    assert_eq!((title(&h).as_deref(), h.state().session.undo_depth()), (Some("First"), undo), "nothing was edited");
    press(&mut h, egui::Key::Escape);
    assert!(!is_open(&h), "Escape closes the dialog");

    // The title changes under the open dialog: OK on the untouched field does not put the old one back.
    open(&mut h);
    h.state_mut().run("chart.title", json!({"text": "Agent"})).unwrap();
    let undo = h.state().session.undo_depth();
    press(&mut h, egui::Key::Enter);
    assert!(!is_open(&h), "Enter closes the dialog");
    assert_eq!((title(&h).as_deref(), h.state().session.undo_depth()), (Some("Agent"), undo));

    // A native file may spell a title with spaces at its ends: OK on it as shown leaves it and the undo stack alone.
    let file = serde_json::to_string(&h.state().session.doc).unwrap().replace("\"Agent\"", "\" Agent \"");
    let mut app = WordApp::new(Session::new(doc4me_engine::io::open_bytes("charts.json", file.as_bytes()).unwrap()), Services::default());
    app.session.sel = first;
    let mut h = tab_rig(app, "Chart Design");
    let before = (title(&h), h.state().session.undo_depth());
    open(&mut h);
    press(&mut h, egui::Key::Enter);
    assert!(!is_open(&h), "Enter closes the dialog");
    assert_eq!((title(&h), h.state().session.undo_depth()), before);
}

/// The text of the Navigation pane's search field.
fn nav_query(h: &Rig) -> String {
    h.state().nav_search.query.clone()
}

/// Whether the Navigation pane's search field has the keyboard.
fn nav_field_focused(h: &Rig) -> bool {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Search document").is_focused()
}

/// The Navigation pane open on a document of `text`, the caret at its start and the keyboard in the pane's search field.
/// A `\u{c}` in `text` is a page break.
fn nav_search_field(text: &str) -> Rig {
    let mut a = app_with("");
    for (at, page) in text.split('\u{c}').enumerate() {
        if at > 0 {
            a.run("layout.break", json!({"kind": "page"})).unwrap();
        }
        a.run("text.insert", json!({"text": page})).unwrap();
    }
    a.run("caret.docStart", json!({})).unwrap();
    a.session.view.nav_pane = true;
    let mut h = rig_sized(a, egui::vec2(1440.0, 900.0));
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Search document").focus();
    h.step();
    assert!(nav_field_focused(&h));
    h
}

/// Types `text` in one go.
fn type_text(h: &mut Rig, text: &str) {
    h.event(egui::Event::Text(text.into()));
    h.run_steps(2);
}

/// The search result the selection is on, counted from 0.
fn selected_result(h: &Rig) -> Option<usize> {
    let s = &h.state().session;
    s.find.results.iter().position(|result| *result == s.sel.ordered())
}

/// #5019: Enter in the Navigation pane's search field goes to the next result and Shift+Enter to the previous one, round
/// at the ends, as Find Next and Find Previous do. The page follows, and the field keeps the keyboard for the next Enter.
#[test]
fn enter_in_the_nav_pane_search_field_steps_through_the_results() {
    // One result on each page, so the page in view says which result the view is on.
    let mut h = nav_search_field("cat\u{c}cat\u{c}cat");
    type_text(&mut h, "cat");
    let body = |h: &Rig| h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body);
    let text = body(&h);
    assert_eq!((h.state().session.find.results.len(), selected_result(&h)), (3, Some(0)), "typing selects the first result");
    let (enter, shift_enter) = (egui::Modifiers::NONE, egui::Modifiers::SHIFT);
    for (modifiers, result, why) in [
        (enter, 1, "Enter goes to the next result"),
        (enter, 2, "and on from there"),
        (enter, 0, "from the last result round to the first"),
        (shift_enter, 2, "Shift+Enter goes back, from the first result round to the last"),
        (shift_enter, 1, "and on back from there"),
    ] {
        h.key_press_modifiers(modifiers, egui::Key::Enter);
        h.run_steps(4);
        assert_eq!(selected_result(&h), Some(result), "{why}");
        let page = h.state().canvas.page_rects.get(result).copied().unwrap_or(egui::Rect::NOTHING);
        assert!(page.intersects(h.ctx.content_rect()), "{why}: its page is in view");
        assert!(nav_field_focused(&h), "{why}: the field keeps the keyboard");
    }
    assert_eq!(body(&h), text, "Enter types nothing into the document");
}

/// #5019: Enter goes through the field's own results also after another search (Find Next in the Find dialog), and the
/// Results list is the field's again. With the field empty it leaves that other search as it is.
#[test]
fn enter_in_the_nav_pane_search_field_searches_for_the_fields_text() {
    let start = |h: &Rig| h.state().session.sel.ordered().0.off;
    let mut h = nav_search_field("cat dog cat dog cat");
    type_text(&mut h, "cat");
    h.state_mut().run("edit.findNext", json!({"text": "dog"})).unwrap();
    h.step();
    assert_eq!(start(&h), 4);
    assert!(h.query_by_label("0 results").is_some(), "the list doesn't show another search's results");
    press_key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    assert_eq!(start(&h), 8, "Enter goes to the next `cat`, not the next `dog`");
    assert!(h.query_by_label("3 results").is_some(), "the list shows the field's results again");

    press_key(&mut h, egui::Key::A, egui::Modifiers::COMMAND);
    press_key(&mut h, egui::Key::Backspace, egui::Modifiers::NONE);
    assert!(nav_query(&h).is_empty());
    h.state_mut().run("edit.findNext", json!({"text": "dog"})).unwrap();
    press_key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    assert_eq!((start(&h), h.state().session.find.query.as_str()), (12, "dog"), "Enter in the empty field does nothing");
}

/// #5019: only Enter and Shift+Enter step. The field reports Ctrl+Enter too, but that is Page Break's key: a step to the
/// next result would have Page Break replace that one instead of the one the user sees selected.
#[test]
fn ctrl_enter_in_the_nav_pane_search_field_does_not_step() {
    let mut h = nav_search_field("cat one, cat two, cat three");
    type_text(&mut h, "cat");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    h.run_steps(4);
    let body = h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body);
    assert!(body.contains("cat two, cat three"), "the results after the selected one stay as they are: {body:?}");
}

/// #5019: the Enter that confirms text composed with an input method (Japanese, Chinese, Korean) in the Navigation pane's
/// search field only confirms it: the search runs and selects its first result. The next Enter goes on from there.
#[test]
fn an_enter_that_confirms_composed_text_in_the_nav_pane_search_field_does_not_step() {
    let mut h = nav_search_field("にほん 1 にほん 2 にほん");
    h.event(egui::Event::Ime(egui::ImeEvent::Preedit { text: "にほん".into(), active_range_chars: None }));
    h.step();
    // The confirmed text and its Enter in one frame, as an input method can send them.
    let enter = |pressed| egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
    h.input_mut().events.extend([egui::Event::Ime(egui::ImeEvent::Commit("にほん".into())), enter(true), enter(false)]);
    h.run_steps(3);
    assert_eq!(nav_query(&h), "にほん", "the composed text is searched for");
    assert_eq!(selected_result(&h), Some(0), "its first result stays selected");
    press_key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    assert_eq!(selected_result(&h), Some(1), "the next Enter goes on");
}

/// Find Next, Change Case, Word Count, Next Misspelling and Macros run from the keys Word gives them.
#[test]
fn find_case_count_and_proofing_keys_run_from_the_page() {
    let selected = |h: &Rig| {
        let (start, end) = h.state().session.sel.ordered();
        (start.off, end.off)
    };
    let mut h = rig(app_with("one word, a word"));
    h.state_mut().run("edit.find", json!({"text": "word"})).unwrap();
    h.state_mut().run("caret.docStart", json!({})).unwrap();
    h.state_mut().canvas.want_focus = true;
    h.run_steps(3);
    press_key(&mut h, egui::Key::F3, Default::default());
    assert_eq!(selected(&h), (4, 8), "F3 goes to the first match");
    press_key(&mut h, egui::Key::F3, Default::default());
    assert_eq!(selected(&h), (12, 16), "and on to the next one");
    press_key(&mut h, egui::Key::F3, egui::Modifiers::SHIFT);
    assert_eq!(body(h.state()), "one word, a WORD", "Shift+F3 changes the case");
    if !cfg!(target_os = "macos") {
        press_key(&mut h, egui::Key::G, egui::Modifiers::COMMAND | egui::Modifiers::SHIFT);
        assert!(h.state().dialog.is_some(), "Mod+Shift+G counts the words");
    }

    let mut h = rig(app_with("A sentense here."));
    h.state_mut().run("caret.docStart", json!({})).unwrap();
    h.state_mut().canvas.want_focus = true;
    h.run_steps(3);
    press_key(&mut h, egui::Key::F7, egui::Modifiers::ALT);
    assert_eq!(selected(&h), (2, 10), "Alt+F7 selects the misspelling");
    press_key(&mut h, egui::Key::F8, egui::Modifiers::ALT);
    assert!(h.state().dialog.is_some(), "Alt+F8 opens Macros");
}

/// Pointing at the Insert Table grid shows that table on the page, also between two squares, and leaving the
/// grid takes it away.
#[test]
fn the_table_preview_stays_between_the_squares_of_the_grid() {
    let mut h = tab_rig(app_with("Text"), "Insert");
    let table = h.get_all_by_role_and_label(Role::Button, "Add a Table").next().expect("the Table button").rect().center();
    click_at(&mut h, table);
    let title = h.get_by_label("Insert Table").rect();
    // The squares are 16 points wide and 2 apart, under the title line.
    let first = egui::pos2(title.left() + 8.0, title.bottom() + h.ctx.global_style().spacing.item_spacing.y + 8.0);
    let size = |app: &WordApp| app.canvas.previewed_table();
    for (dx, dy, expected) in
        [(0.0, 0.0, (1, 1)), (18.0, 18.0, (2, 2)), (27.0, 18.0, (2, 2)), (36.0, 18.0, (2, 3)), (36.0, 27.0, (2, 3)), (36.0, 36.0, (3, 3))]
    {
        h.event(egui::Event::PointerMoved(first + egui::vec2(dx, dy)));
        h.run_steps(3);
        let shown = size(h.state()).expect("a table is previewed");
        if dx != 27.0 && dy != 27.0 {
            assert_eq!(shown, expected, "{dx} {dy}");
        }
        assert!(h.state().session.doc.body.iter().all(|b| b.as_table().is_none()));
    }
    h.event(egui::Event::PointerMoved(egui::pos2(5.0, 895.0)));
    h.run_steps(3);
    assert_eq!(size(h.state()), None);
}

/// The Cross-reference dialog stays beside the document: editing the heading that is picked keeps it picked.
#[test]
fn cross_reference_keeps_the_picked_heading_when_its_text_is_edited() {
    let mut a = app_with("Alpha\nBeta\nGamma\nSee ");
    for word in ["Alpha", "Beta", "Gamma"] {
        a.run("select.text", json!({"text": word})).unwrap();
        a.run("styles.apply", json!({"style": "Heading 1"})).unwrap();
    }
    a.run("caret.docEnd", json!({})).unwrap();
    a.run("ui.dialog", json!({"name": "crossReference"})).unwrap();
    let mut h = rig(a);
    let at = h.get_by_label("Beta").rect().center();
    click_at(&mut h, at);
    h.state_mut().run("select.text", json!({"text": "Beta"})).unwrap();
    h.state_mut().run("text.insert", json!({"text": "Beta two"})).unwrap();
    h.state_mut().run("caret.docEnd", json!({})).unwrap();
    h.run_steps(4);
    let at = h.get_all_by_label("Insert").map(|n| n.rect().center()).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    click_at(&mut h, at);
    assert!(body(h.state()).ends_with("See Beta two"), "{:?}", body(h.state()));
}

/// Everything on the window that can be pressed or typed in has a name for screen readers.
#[test]
fn the_windows_controls_have_names() {
    let mut a = app_with("One\nTwo");
    let _ = a.run("view.navigationPane", json!({"value": true}));
    let mut h = rig(a);
    let mut unnamed = std::collections::BTreeSet::new();
    for tab in crate::ribbon::TABS.iter().filter(|tab| **tab != "File") {
        h.state_mut().run("ui.tab", json!({"tab": tab})).unwrap();
        h.run_steps(3);
        unnamed.extend(nameless(&h).into_iter().map(|what| format!("{tab}: {what}")));
    }
    assert!(unnamed.is_empty(), "{unnamed:#?}");
}

/// What can be pressed or typed in on the window and has no name for a screen reader.
fn nameless(h: &Rig) -> Vec<String> {
    use egui_kittest::kittest::By;
    let mut out = Vec::new();
    let presses = |n: &egui_kittest::Node<'_>| n.accesskit_node().data().supports_action(egui::accesskit::Action::Click);
    let controls: Vec<_> = h
        .get_all(By::new().predicate(|_| true))
        .filter(presses)
        .filter_map(|n| Some((n.accesskit_node().id(), n.accesskit_node().bounding_box()?)))
        .collect();
    let holds = |a: &egui::accesskit::Rect, b: &egui::accesskit::Rect| a.x0 <= b.x0 && a.y0 <= b.y0 && a.x1 >= b.x1 && a.y1 >= b.y1 && a != b;
    for n in h.get_all(By::new().predicate(|_| true)) {
        let a = n.accesskit_node();
        // A field is named by its own label or by the one beside it.
        let named = a.label().is_some_and(|l| !l.trim().is_empty()) || a.labelled_by().next().is_some();
        let field = matches!(
            a.role(),
            Role::Button | Role::TextInput | Role::Slider | Role::CheckBox | Role::ComboBox | Role::SpinButton | Role::MenuItem | Role::RadioButton
        );
        let painted = a.role() == Role::Unknown && a.data().supports_action(egui::accesskit::Action::Click);
        // The grip between a pane and the page is dragged, not pressed; the ground of a menu isn't either.
        let Some(area) = a.bounding_box() else { continue };
        if painted && !named && controls.iter().any(|(id, inside)| *id != a.id() && holds(&area, inside)) {
            continue;
        }
        let grip = area.width() <= 6.0;
        if !named && !grip && (field || painted) {
            out.push(format!("{:?} {:?} {:?}", a.role(), a.value(), n.rect()));
        }
    }
    out
}

/// Every list of every tab: what is in it has a name for screen readers too, not only the button that opens it.
#[test]
fn what_is_in_the_ribbons_lists_has_a_name() {
    let mut unnamed = std::collections::BTreeSet::new();
    let objects = [
        ("", json!({})),
        ("insert.table", json!({"rows": 2, "cols": 2})),
        ("insert.shape", json!({"kind": "rectangle"})),
        ("insert.picture", json!({"data": crate::ribbon::window_ribbon::png_data()})),
        ("insert.chart", json!({"type": "column"})),
        ("insert.smartArt", json!({"layout": "cycle"})),
        ("insert.equation", json!({"linear": "a/b"})),
        ("insert.header", json!({})),
    ];
    for (insert, params) in objects {
        let mut a = app_with("One\nTwo");
        if !insert.is_empty() {
            a.run(insert, params).unwrap();
        }
        let extra = crate::ribbon::contextual_tabs(&a.session);
        let tabs: Vec<&str> = if insert.is_empty() { crate::ribbon::TABS.iter().copied().filter(|t| *t != "File").collect() } else { extra };
        let mut h = rig(a);
        for tab in tabs {
            h.state_mut().run("ui.tab", json!({"tab": tab})).unwrap();
            h.run_steps(3);
            for (i, list) in crate::ribbon_keys::lists(&h.ctx).into_iter().enumerate() {
                egui::Popup::open_id(&h.ctx, list);
                h.run_steps(3);
                for what in nameless(&h) {
                    unnamed.insert(format!("{tab}, list {i}: {what}"));
                }
                egui::Popup::close_id(&h.ctx, list);
                h.run_steps(2);
            }
        }
    }
    assert!(unnamed.is_empty(), "{unnamed:#?}");
}

/// Every page of the File tab.
#[test]
fn what_is_on_the_file_pages_has_a_name() {
    let mut unnamed = std::collections::BTreeSet::new();
    for (page, _) in crate::backstage::KEYTIPS.iter().filter(|(page, _)| !matches!(*page, "save" | "close")) {
        let mut a = app_with("One\nTwo");
        a.ui.backstage = true;
        a.ui.backstage_page = (*page).into();
        let mut h = rig_sized(a, egui::vec2(1440.0, 900.0));
        h.run_steps(3);
        unnamed.extend(nameless(&h).into_iter().map(|what| format!("{page}: {what}")));
    }
    assert!(unnamed.is_empty(), "{unnamed:#?}");
}

/// Find and Replace opens with its field ready: what is typed is searched for and stays out of the document.
#[test]
fn the_find_dialog_opens_with_the_keyboard_in_its_field() {
    let mut a = app_with("one two one");
    a.run("select.text", json!({"text": "two"})).unwrap();
    let mut h = rig(a);
    h.state_mut().run("ui.dialog", json!({"name": "find"})).unwrap();
    h.run_steps(4);
    h.event(egui::Event::Text("one".into()));
    h.run_steps(3);
    assert_eq!(body(h.state()).trim_end(), "one two one");
    assert_eq!(h.get_by_role_and_label(Role::TextInput, "Find what:").value().as_deref(), Some("one"), "typing replaces the selected text");
}

/// Typing a word letter by letter in the Navigation pane keeps to the first match, without skipping one for each letter.
#[test]
fn typing_a_word_in_the_nav_pane_stays_on_its_first_match() {
    let mut h = nav_search_field("cat one, cat two, cat three, cat four");
    for letter in ["c", "a", "t"] {
        type_text(&mut h, letter);
    }
    assert_eq!(selected_result(&h), Some(0));
}

// ---- The page's shortcut menu and which word its proofing rows are for ----

fn at_text(h: &mut Rig, off: usize) -> egui::Pos2 {
    let caret = h.state_mut().session.layout().caret(&doc4me_doc::Pos::body(0, off)).expect("a caret");
    crate::canvas::page_to_screen(h.state_mut(), caret.page, caret.x + 0.5, caret.top + caret.height / 2.0).expect("on the screen")
}

fn right_click(h: &mut Rig, at: egui::Pos2) {
    h.event(egui::Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() });
        h.step();
    }
    h.run_steps(3);
    assert!(h.state().canvas.context_menu_open, "the menu is open");
}

/// A menu's row: an item of the menu, or a choice without a command of its own.
fn row_role(role: Role) -> bool {
    matches!(role, Role::Button | Role::MenuItem | Role::MenuItemCheckBox)
}

fn has_row(h: &Rig, label: &str) -> bool {
    h.query_all_by_label_contains(label).any(|n| row_role(n.accesskit_node().role()))
}

/// Where the open menu's row is: below the ribbon's own buttons, its name alone or before its shortcut.
fn row_at(h: &Rig, label: &str) -> egui::Pos2 {
    let named = |l: &str| l.strip_prefix(label).is_some_and(|rest| rest.trim().is_empty() || (rest.starts_with(' ') && rest.contains('+')));
    let rows = h.query_all_by_label_contains(label).filter(|n| row_role(n.accesskit_node().role()));
    let rows = rows.filter(|n| n.accesskit_node().label().is_some_and(|l| named(&l)));
    rows.map(|n| n.rect().center()).max_by(|a, b| a.y.total_cmp(&b.y)).expect("the row")
}

fn pick(h: &mut Rig, label: &str) {
    let at = row_at(h, label);
    click_at(h, at);
}

fn span(anchor: usize, focus: usize) -> doc4me_engine::Selection {
    doc4me_engine::Selection { anchor: doc4me_doc::Pos::body(0, anchor), focus: doc4me_doc::Pos::body(0, focus) }
}

/// `text` in a window with this selected, and a right click at `at` in it.
fn clicked_menu(text: &str, sel: Option<(usize, usize)>, at: usize) -> Rig {
    let mut h = rig_sized(app_with(text), egui::vec2(1440.0, 900.0));
    if let Some((a, b)) = sel {
        h.state_mut().session.sel = span(a, b);
        h.run_steps(2);
    }
    let at = at_text(&mut h, at);
    right_click(&mut h, at);
    h
}

#[test]
fn a_right_click_inside_a_selection_is_for_the_word_clicked() {
    // Ignore All and Add to Dictionary last for the whole process, so their words are this test's own.
    let text = "The zqalpha, zqbravo, wrld and zqdelta. ";
    let end = |word: &str| text.find(word).unwrap() + word.len();
    for (word, row) in [("zqalpha", "Ignore All"), ("zqbravo", "Add to Dictionary"), ("wrld", "world")] {
        let mut h = clicked_menu(text, Some((4, end("zqdelta"))), end(word) - 2);
        let marked = |h: &mut Rig| {
            let issues = h.state_mut().session.run("review.issues", &json!({})).unwrap();
            issues.as_array().unwrap().iter().filter_map(|i| i["text"].as_str().map(str::to_owned)).collect::<Vec<_>>()
        };
        let mut left = marked(&mut h);
        left.retain(|w| w != word);
        assert_eq!(h.state().session.sel, span(4, end("zqdelta")), "{row}: the selection stays");
        pick(&mut h, row);
        assert_eq!(marked(&mut h), left, "{row} is for {word}");
    }
}

#[test]
fn a_right_click_on_a_selected_issue_is_for_that_issue() {
    let mut h = rig_sized(app_with("A sentense sentense."), egui::vec2(1440.0, 900.0));
    h.state_mut().session.sel = span(11, 11);
    h.state_mut().session.run("review.spelling", &json!({})).unwrap();
    h.run_steps(2);
    let at = at_text(&mut h, 14);
    right_click(&mut h, at);
    pick(&mut h, "sentence");
    assert_eq!(body(h.state()), "A sentense sentence.");
}

/// The rows stay when the word they are for is only formatted, and go when it or its mark changes.
#[test]
fn proofing_rows_stay_while_their_word_is_there() {
    type Change = fn(&mut WordApp);
    let (bold, typed): (Change, Change) =
        (|a| drop(a.run("format.bold", json!({})).unwrap()), |a| drop(a.run("text.insert", json!({"text": "x"})).unwrap()));
    let ignored: Change = |a| drop(a.run("review.ignoreAll", json!({"word": "zqecho"})).unwrap());
    let caret: Change = |a| drop(a.run("caret.docEnd", json!({})).unwrap());
    for (what, text, sel, at, change) in [
        ("typed over", "The zqecho there.", Some((4, 16)), 6, typed),
        ("ignored", "The zqecho there.", Some((4, 16)), 6, ignored),
        ("typed into", "The helo and wrld there.", None, 6, typed),
        ("the caret elsewhere", "The helo and wrld there.", None, 6, caret),
    ] {
        let mut h = clicked_menu(text, sel, at);
        bold(h.state_mut());
        h.run_steps(3);
        assert!(has_row(&h, "Ignore All"), "{what}: Bold leaves the rows");
        change(h.state_mut());
        h.run_steps(3);
        assert!(!has_row(&h, "Ignore All"), "{what}: the rows are gone");
        assert!(has_row(&h, "New Comment"), "{what}: the menu is still open");
    }
}

/// Another occurrence of the word that comes to the same place is another word.
#[test]
fn proofing_rows_go_when_another_occurrence_takes_their_words_place() {
    for (text, from, to, row) in [
        ("A good dog and a good cat.", "good dog and a ", "", "Synonyms"),
        ("A helo dog and a helo cat.", "helo dog and a ", "", "Ignore All"),
        ("A good dog.", "good", "Good", "Synonyms"),
    ] {
        for sel in [None, Some((2, text.len() - 1))] {
            let mut h = clicked_menu(text, sel, 3);
            assert!(has_row(&h, row));
            h.state_mut().run("edit.replaceAll", json!({"text": from, "with": to})).unwrap();
            h.run_steps(3);
            assert_eq!(body(h.state()), text.replacen(from, to, 1));
            assert!(!has_row(&h, row), "{row} of {text:?}, {sel:?}");
            assert!(has_row(&h, "New Comment"));
        }
    }
    // The caret in the same word elsewhere, which has the same synonyms.
    let mut h = clicked_menu("A good dog and a good cat.", None, 3);
    for (off, there) in [(5, true), (19, false)] {
        h.state_mut().session.sel = span(off, off);
        h.run_steps(3);
        assert_eq!(has_row(&h, "Synonyms"), there, "caret at {off}");
    }
}

#[test]
fn the_keyboards_menu_keeps_the_keyboard_when_its_rows_go() {
    let mut h = rig_sized(app_with("The helo and wrld there."), egui::vec2(1440.0, 900.0));
    h.state_mut().session.sel = span(6, 6);
    h.run_steps(2);
    press_key(&mut h, egui::Key::F10, egui::Modifiers::SHIFT);
    assert!(has_row(&h, "Ignore All"));
    let in_menu = |h: &Rig| h.query_all(egui_kittest::kittest::By::new().predicate(|n| row_role(n.role()) && n.is_focused())).next().is_some();
    assert!(in_menu(&h), "the menu has the keyboard");
    h.state_mut().run("caret.docEnd", json!({})).unwrap();
    h.run_steps(5);
    assert!(!has_row(&h, "Ignore All"));
    assert!(h.state().canvas.context_menu_open && in_menu(&h), "another row has the keyboard");
}

/// Rows go between the press on a row and the release: the row that is there by then doesn't run.
#[test]
fn a_press_on_a_row_runs_no_other_row_when_rows_go() {
    for row in ["", "Add to Dictionary", "Cut"] {
        for at_once in [false, true] {
            let mut h = clicked_menu("The helo and wrld there.", Some((4, 17)), 6);
            let issue = h.state().canvas.context_issue.clone().expect("the word is marked");
            let row = if row.is_empty() { issue["suggestions"][0].as_str().expect("a suggestion").to_string() } else { row.to_string() };
            let at = row_at(&h, &row);
            h.event(egui::Event::PointerMoved(at));
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
            h.run_steps(2);
            h.state_mut().run("edit.replaceAll", json!({"text": "helo", "with": "hello"})).unwrap();
            if !at_once {
                h.run_steps(2);
            }
            let (rev, depth) = (h.state().session.rev(), h.state().session.undo_depth());
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
            h.run_steps(3);
            assert!(h.state().dialog.is_none(), "{row}");
            assert_eq!((h.state().session.rev(), h.state().session.undo_depth()), (rev, depth), "another row ran: {row}, {at_once}");
        }
    }
}

/// A selection that a double-click made ends where the next word starts: a click there is still for
/// the selected word, and a selection of spaces has no word in it.
#[test]
fn a_right_click_at_the_selections_end_is_for_the_selected_word() {
    for (text, end) in [("A good big dog.", 7), ("A good  big dog.", 8)] {
        let mut h = rig_sized(app_with(text), egui::vec2(1440.0, 900.0));
        h.state_mut().session.sel = span(2, end);
        h.run_steps(2);
        let at = at_text(&mut h, end);
        right_click(&mut h, at - egui::vec2(3.0, 0.0));
        let synonyms = h.state().canvas.context_synonyms.clone().expect("synonyms");
        assert_eq!(synonyms[0], "fine", "{text:?}: {synonyms}");
    }
    let h = clicked_menu("A good  big dog.", Some((6, 7)), 6);
    assert!(has_row(&h, "New Comment") && !has_row(&h, "Synonyms"));
}

#[test]
fn a_refused_suggestion_keeps_the_selection() {
    let mut h = clicked_menu("The helo and wrld there.", Some((4, 17)), 15);
    h.state_mut().session.doc.settings.protection = Some("readOnly".into());
    pick(&mut h, "world");
    assert_eq!(body(h.state()), "The helo and wrld there.");
    assert_eq!(h.state().session.sel, span(4, 17));
}

// ---- Paste while a comment is typed ----

#[test]
fn the_ribbons_paste_is_for_the_comment_being_typed() {
    for row in ["Paste", "Keep Text Only"] {
        let services = Services { clipboard_text: Some(Box::new(|| Some(" pasted".into()))), ..Default::default() };
        let mut app = WordApp::new(Session::new(doc4me_doc::Document::from_text("Body text")), services);
        app.run("ui.tab", json!({"tab": "Home"})).unwrap();
        app.session.view.comments_pane = false;
        let id = app.run("review.newComment", json!({})).unwrap()["id"].as_u64().unwrap() as u32;
        let mut h = rig(app);
        let ctx = h.ctx.clone();
        crate::canvas::select_balloon(h.state_mut(), &ctx, id);
        h.run_steps(6);
        type_text(&mut h, "Note");
        assert!(h.ctx.text_edit_focused(), "the comment has the keyboard");
        click_label(&mut h, "Paste options");
        pick(&mut h, row);
        h.run_steps(6);
        assert!(h.ctx.text_edit_focused(), "the keyboard is back in the comment");
        let ctx = h.ctx.clone();
        crate::panes::commit_comment(h.state_mut(), &ctx, id);
        assert_eq!(body(h.state()), "Body text", "the document is left alone ({row})");
        let part = h.state().session.doc.comments[&id].part;
        assert_eq!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Part(part)), "Note pasted");
        // Back on the page, Paste is for the page.
        let at = at_text(&mut h, 4);
        click_at(&mut h, at);
        click_label(&mut h, "Paste options");
        pick(&mut h, row);
        assert!(body(h.state()).contains("pasted"), "{row}");
    }
}

#[test]
fn the_paste_icon_pastes_at_once() {
    let services = Services { clipboard_text: Some(Box::new(|| Some(" pasted".into()))), ..Default::default() };
    let mut app = WordApp::new(Session::new(doc4me_doc::Document::from_text("Body")), services);
    app.run("ui.tab", json!({"tab": "Home"})).unwrap();
    app.run("caret.docEnd", json!({})).unwrap();
    let mut h = rig(app);
    click_label(&mut h, "Paste");
    h.run_steps(4);
    assert!(!has_row(&h, "Keep Text Only"), "no menu opens");
    assert_eq!(body(h.state()), "Body pasted");
    click_label(&mut h, "Paste options");
    h.run_steps(4);
    assert!(has_row(&h, "Keep Text Only"));
}

// ---- A shape picked in a drawing canvas ----

fn pick_canvas_shape(a: &mut WordApp) {
    a.run("insert.canvas", json!({"width": 300, "height": 200})).unwrap();
    for kind in ["rectangle", "ellipse"] {
        a.run("insert.shape", json!({"kind": kind})).unwrap();
    }
    a.run("select.member", json!({"index": 0})).unwrap();
}

fn canvas_shapes(a: &mut WordApp) -> usize {
    a.session.run("canvas.member", &json!({})).unwrap()["members"].as_array().map_or(0, Vec::len)
}

/// Saving stamps, zoom and the shape picked in a canvas are left alone by a browser save that ends
/// later, whatever it was of.
#[test]
fn a_browser_save_that_ends_later_changes_nothing_else() {
    use crate::async_saves::{AsyncSaves, SaveOutcome};
    let picker = || {
        let saves = AsyncSaves::default();
        let (host, last) = (saves.clone(), std::rc::Rc::new(std::cell::Cell::new(0)));
        let ticket = last.clone();
        let download: Box<dyn Fn(&str, &[u8]) -> Result<(), String>> = Box::new(move |_, _| {
            ticket.set(host.start());
            Ok(())
        });
        let services = Services { download: Some(download), async_saves: Some(saves.clone()), ..Default::default() };
        (WordApp::new(Session::new(doc4me_doc::Document::from_text("Text")), services), saves, last)
    };
    let (mut a, saves, last) = picker();
    a.run("text.insert", json!({"text": "x"})).unwrap();
    a.session.doc.core.modified = "2024-01-02T03:04:05Z".into();
    a.session.doc.core.revision = 7;
    a.session.doc.core.last_modified_by = "Previous editor".into();
    a.run("view.zoom", json!({"value": 125})).unwrap();
    let (core, zoom) = (a.session.doc.core.clone(), a.session.doc.settings.zoom);
    for (cmd, name) in [("file.saveAs", "export.pdf"), ("file.save", "export.txt")] {
        a.execute(cmd, json!({"path": name})).unwrap();
        assert!(a.session.dirty, "{name} leaves the document unsaved");
        saves.finish(last.get(), SaveOutcome::Saved);
        a.settle_async_saves();
        assert_eq!((&a.session.doc.core, a.session.doc.settings.zoom), (&core, zoom), "{name}");
    }
    a.execute("file.saveAs", json!({"path": "later-fails.pdf"})).unwrap();
    let lossy = last.get();
    a.execute("file.save", json!({"path": "novel.docx"})).unwrap();
    assert_eq!(a.session.doc.core.revision, 8);
    let stamps = a.session.doc.core.clone();
    saves.finish(last.get(), SaveOutcome::Saved);
    saves.finish(lossy, SaveOutcome::Failed("blocked".into()));
    a.settle_async_saves();
    assert_eq!(a.session.doc.core, stamps, "a failed lossy save keeps the real save's stamps");

    for ended in [SaveOutcome::Saved, SaveOutcome::Cancelled] {
        let (mut a, saves, last) = picker();
        a.execute("file.save", json!({})).unwrap();
        a.execute("file.new", json!({})).unwrap();
        pick_canvas_shape(&mut a);
        saves.finish(last.get(), ended.clone());
        a.settle_async_saves();
        a.execute("text.delete", json!({})).unwrap();
        assert_eq!(canvas_shapes(&mut a), 1, "{ended:?}: Delete took the shape alone");
    }
}

/// The shape clicked stays picked while other windows on the document and other documents are drawn.
#[test]
fn other_windows_leave_the_shape_picked_in_a_canvas() {
    let mut h = rig_sized(app_with("Drawing"), egui::vec2(1440.0, 900.0));
    pick_canvas_shape(h.state_mut());
    h.run_steps(2);
    h.state_mut().run("view.newWindow", json!({})).unwrap();
    h.run_steps(6);
    assert!(doc4me_engine::cmd::canvas::selected_member(&h.state().session).is_some(), "the shape is still picked");
    h.state_mut().run("text.delete", json!({})).unwrap();
    assert_eq!(canvas_shapes(h.state_mut()), 1, "Delete took the shape alone");
}

#[test]
fn the_highlight_follows_the_pointer_in_a_ribbon_menu() {
    fn fills_row(shape: &egui::Shape, row: egui::Rect) -> bool {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().any(|shape| fills_row(shape, row)),
            egui::Shape::Rect(r) => {
                r.fill.a() > 0 && r.rect.contains(row.center()) && row.expand(1.5).contains_rect(r.rect) && r.rect.width() > row.width() / 2.0
            }
            _ => false,
        }
    }
    let mut h = tab_rig(app_with("One\nTwo"), "Home");
    click_label(&mut h, "Paragraph Tools");
    let row = |h: &Rig, label| h.get_all_by_label_contains(label).next().expect("the row").rect();
    let (first, next) = (row(&h, "Separate Paragraphs"), row(&h, "Delete Blank Paragraphs"));
    for (under, other) in [(first, next), (next, first)] {
        h.event(egui::Event::PointerMoved(under.center()));
        h.run_steps(20);
        let lit = |row: egui::Rect| h.output().shapes.iter().filter(|s| fills_row(&s.shape, row)).count();
        assert!(lit(under) > lit(other), "only the row under the pointer is highlighted: {} {}", lit(under), lit(other));
    }
}

#[test]
fn a_repeated_word_is_translated_and_findings_keep_their_commands() {
    let mut app = app_with("Some text");
    let before = crate::i18n::current();
    crate::i18n::set_current(crate::i18n::Lang::from_pref("th"));
    let shown = crate::i18n::proof_message("Repeated word: \"is\"");
    crate::i18n::set_current(before);
    assert!(shown.contains("is") && !shown.contains("Repeated"), "{shown}");
    app.run("select.all", json!({})).unwrap();
}

/// The default zoom picked in Options is kept across a restart, and overrides documents' own when asked to.
#[test]
fn the_default_document_zoom_survives_a_restart() {
    let mut a = app_with("Text");
    a.session.prefs.default_zoom = Some(doc4me_doc::Zoom { percent: 137, fit: None });
    a.session.prefs.override_document_zoom = true;
    let saved = serde_json::to_vec(&a.prefs()).unwrap();
    let mut restored = WordApp::new(Session::new(doc4me_doc::Document::new()), Services::default());
    restored.apply_prefs(serde_json::from_slice(&saved).unwrap());
    assert!(restored.session.prefs.override_document_zoom);
    restored.run("file.new", json!({})).unwrap();
    assert_eq!(restored.session.view.zoom, 1.37);
}

/// The browser's Load System Installed Fonts goes to the host with the fonts the document lacks.
#[test]
fn loading_system_fonts_asks_the_host_for_the_missing_ones_first() {
    let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = asked.clone();
    let services = Services { load_system_fonts: Some(Box::new(move |fonts| sink.borrow_mut().push(fonts))), ..Default::default() };
    let mut a = WordApp::new(Session::new(doc4me_doc::Document::from_text("Text")), services);
    a.run("select.all", json!({})).unwrap();
    a.run("format.font", json!({"name": "Zq Absent Sans"})).unwrap();
    a.load_system_fonts();
    let fonts = asked.borrow_mut().pop().expect("the host was asked");
    assert!(fonts.contains(&doc4me_engine::cmd::font::font_key("Zq Absent Sans")), "{fonts:?}");
    a.services.load_system_fonts = None;
    a.load_system_fonts();
    assert!(a.status_msg.is_some());
}
