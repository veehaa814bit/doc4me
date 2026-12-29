//! The Navigation pane's search: Ctrl+F goes to it, and what it found is marked on the pages.

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::WordApp;
use crate::window_app::{body_text, harness};

type Rig = egui_kittest::Harness<'static, WordApp>;

fn rig(text: &str) -> Rig {
    let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text(text)), crate::Services::default());
    app.session.view.nav_pane = true;
    let mut h = harness(app);
    h.run_steps(3);
    h
}

fn search_for(h: &mut Rig, text: &str) {
    h.get_by_role_and_label(Role::TextInput, "Search document").focus();
    h.step();
    h.event(egui::Event::Text(text.into()));
    h.run_steps(2);
}

/// How many matches the pages mark.
fn marked(h: &mut Rig) -> usize {
    let layout = h.state_mut().session.layout();
    crate::canvas::found_marks(h.state_mut(), &layout).len()
}

fn listed(h: &Rig, n: usize) -> bool {
    h.query_by_label(&format!("{n} results")).is_some()
}

fn field(h: &Rig) -> (bool, Option<String>) {
    let node = h.get_by_role_and_label(Role::TextInput, "Search document");
    (node.is_focused(), node.value())
}

#[test]
fn the_pages_mark_what_the_pane_found_on_every_tab() {
    let mut h = rig("Kilns fire clay. Kilns cool.");
    assert_eq!(marked(&mut h), 0);
    search_for(&mut h, "Kilns");
    assert_eq!(h.state().ui.nav_tab, "results");
    assert_eq!(marked(&mut h), 2);
    for (label, key) in [("Headings", "headings"), ("Pages", "pages"), ("Objects", "objects"), ("Results", "results")] {
        h.get_by_label(label).click();
        h.run_steps(4);
        assert_eq!(h.state().ui.nav_tab, key);
        assert_eq!(marked(&mut h), 2, "{key}");
    }
    h.state_mut().run("view.navigationPane", json!({"value": false})).unwrap();
    h.run_steps(2);
    assert_eq!(marked(&mut h), 0, "the marks go with the pane");
}

#[test]
fn another_search_is_not_marked_as_the_panes() {
    let mut h = rig("Kilns fire clay. kilns cool. Kilnstones warm.");
    h.state_mut().run("edit.findNext", json!({"text": "Kilns"})).unwrap();
    h.step();
    assert_eq!(marked(&mut h), 0, "Find Next alone marks nothing");
    search_for(&mut h, "cool");
    assert_eq!((marked(&mut h), listed(&h, 1)), (1, true));
    h.state_mut().run("edit.findNext", json!({"text": "Kilns"})).unwrap();
    h.step();
    assert_eq!((marked(&mut h), listed(&h, 0)), (0, true));

    // The same text with other options, or in a selection, is another search too.
    for (select, params) in [
        (true, json!({"text": "Kilns", "in": "selection"})),
        (false, json!({"text": "Kilns", "matchCase": true})),
        (false, json!({"text": "Kilns", "wholeWord": true})),
    ] {
        let mut h = rig("Kilns fire clay. kilns cool. Kilnstones warm.");
        search_for(&mut h, "Kilns");
        assert_eq!((marked(&mut h), listed(&h, 3)), (3, true));
        if select {
            let (a, b) = (doc4me_doc::Pos::body(0, 0), doc4me_doc::Pos::body(0, 10));
            h.state_mut().run("select.range", json!({"anchor": a, "focus": b})).unwrap();
        }
        h.state_mut().run("edit.advancedFind", params.clone()).unwrap();
        h.run_steps(2);
        assert!(!h.state().session.find.results.is_empty(), "{params}");
        assert_eq!((marked(&mut h), listed(&h, 0)), (0, true), "{params}");
    }
}

#[test]
fn find_next_and_edits_keep_the_panes_marks() {
    let mut h = rig("Kilns fire clay. kilns cool. Kilnstones warm.");
    search_for(&mut h, "Kilns");
    for command in ["edit.findNext", "edit.findPrevious"] {
        h.state_mut().run(command, json!({})).unwrap();
        h.run_steps(2);
        assert_eq!((marked(&mut h), listed(&h, 3)), (3, true), "{command}");
    }
    let places = |h: &mut Rig| {
        let layout = h.state_mut().session.layout();
        crate::canvas::found_marks(h.state_mut(), &layout).iter().map(|(_, _, r)| r.x).collect::<Vec<_>>()
    };
    let before = places(&mut h);
    h.state_mut().run("caret.docStart", json!({})).unwrap();
    h.state_mut().run("text.insert", json!({"text": "Two "})).unwrap();
    h.run_steps(2);
    assert_eq!((marked(&mut h), listed(&h, 3)), (3, true));
    assert_ne!(places(&mut h), before, "the marks move with their words");
    h.state_mut().run("edit.findNext", json!({})).unwrap();
    h.run_steps(2);
    assert_eq!((marked(&mut h), listed(&h, 3)), (3, true));
}

#[test]
fn ctrl_f_searches_for_the_selected_text_and_takes_the_keyboard() {
    let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("one two one\nthree^ one")), crate::Services::default());
    app.run("select.range", json!({"anchor": doc4me_doc::Pos::body(0, 8), "focus": doc4me_doc::Pos::body(0, 11)})).unwrap();
    app.canvas.want_focus = true;
    let mut h = harness(app);
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    h.run_steps(3);
    assert!(h.state().dialog.is_none(), "the pane, not the dialog");
    assert_eq!(field(&h), (true, Some("one".into())));
    assert_eq!((h.state().session.selected_text().as_str(), h.state().session.sel.ordered().0.off), ("one", 8), "the selected word is its own match");
    assert_eq!((marked(&mut h), listed(&h, 3)), (3, true));
    assert_eq!(h.state().canvas.mini_dismissed.as_ref(), Some(&h.state().session.sel), "the formatting bar is away");

    // Typing replaces the box's text, not the document's.
    h.event(egui::Event::Text("two".into()));
    h.run_steps(2);
    assert_eq!(field(&h), (true, Some("two".into())));
    assert_eq!(body_text(h.state()), "one two one\nthree^ one");
    assert_eq!(marked(&mut h), 1);

    // With nothing selected the last search is there to go on with; a `^` stands for itself.
    h.state_mut().run("caret.docStart", json!({})).unwrap();
    h.state_mut().canvas.want_focus = true;
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    h.run_steps(3);
    assert_eq!(field(&h), (true, Some("two".into())));
    h.state_mut().run("select.range", json!({"anchor": doc4me_doc::Pos::body(1, 0), "focus": doc4me_doc::Pos::body(1, 6)})).unwrap();
    h.state_mut().run("edit.find", json!({})).unwrap();
    h.run_steps(3);
    assert_eq!(field(&h).1.as_deref(), Some("three^^"));
    assert_eq!((h.state().session.selected_text().as_str(), marked(&mut h)), ("three^", 1));

    // Several paragraphs are nothing to search for: the box keeps what it had.
    h.state_mut().run("select.all", json!({})).unwrap();
    h.state_mut().run("edit.find", json!({})).unwrap();
    h.run_steps(3);
    assert_eq!(field(&h), (true, Some("three^^".into())));
}

#[test]
fn a_search_without_a_match_leaves_the_selection() {
    let mut h = rig("one two one");
    h.state_mut().run("select.text", json!({"text": "two"})).unwrap();
    search_for(&mut h, "zebra");
    assert_eq!(h.state().session.selected_text(), "two");
    assert_eq!((marked(&mut h), listed(&h, 0)), (0, true));
}
