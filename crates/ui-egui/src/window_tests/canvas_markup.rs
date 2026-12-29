use super::*;
use crate::WordApp;
use crate::table_border_tests::H;
use crate::table_border_tests::steps;
use crate::window_rig::BuildApp as _;
use crate::window_rig::Shown as _;
use doc4me_doc::Pos;
use doc4me_doc::StoryRef;
use egui::Pos2;
use egui::Rect;
use egui::vec2;
use egui_kittest::kittest::Queryable;
use serde_json::json;

/// A harness around `a` that runs the app's frame at the default step time, after six frames
/// that settle layout.
pub(crate) fn window(a: WordApp) -> H {
    window_dt(a, None)
}

/// [`window`] with a chosen step time (the time one frame adds), for gestures whose outcome
/// depends on how long frames last.
pub(crate) fn window_dt(a: WordApp, dt: Option<f32>) -> H {
    sized_window(a, egui::vec2(1440.0, 900.0), dt, 6)
}

/// A harness around `a` in a window of `size`, with step time `dt` (the default when `None`),
/// after `settle` frames: a smaller window and fewer frames keep a test that needs little of
/// the window fast.
pub(crate) fn sized_window(a: WordApp, size: egui::Vec2, dt: Option<f32>, settle: usize) -> H {
    let mut b = crate::window_rig::builder().with_size(size);
    if settle == 0 {
        // Stop kittest's build-time settle loop after one step when the caller wants zero settle frames.
        b = b.with_max_steps(0);
    }
    if let Some(dt) = dt {
        b = b.with_step_dt(dt);
    }
    let mut h = b.build_app(a);
    steps(&mut h, settle);
    h
}

/// A pointer button event at `at`.
pub(crate) fn button(at: Pos2, button: egui::PointerButton, pressed: bool) -> egui::Event {
    egui::Event::PointerButton { pos: at, button, pressed, modifiers: Default::default() }
}

/// A primary click at `at` (press and release a frame apart).
pub(crate) fn click_at(h: &mut H, at: Pos2) {
    h.event(button(at, egui::PointerButton::Primary, true));
    h.step();
    h.event(button(at, egui::PointerButton::Primary, false));
    h.step();
}

/// A primary double click at `at`: lets any prior click age past egui's double click delay, sends two clicks inside it,
/// then one frame for the resulting UI change to draw.
pub(crate) fn double_click_at(h: &mut H, at: Pos2) {
    let delay = h.ctx.options(|o| o.input_options.max_double_click_delay);
    let dt = f64::from(h.ctx.input(|i| i.predicted_dt)).max(1e-3);
    // Let any prior click clear `delay` by Click 1's release (at least 2*dt later).
    let since = f64::from(h.ctx.input(|i| i.pointer.time_since_last_click()));
    if since + 2.0 * dt <= delay + 1e-3 {
        steps(h, ((delay + 1e-3 - since - 2.0 * dt) / dt).ceil() as usize);
    }
    for _ in 0..2 {
        h.event(button(at, egui::PointerButton::Primary, true));
        h.step();
        h.event(button(at, egui::PointerButton::Primary, false));
        h.step();
    }
    h.step();
}

/// A primary drag from `from` to `to` in six moves.
pub(crate) fn drag_between(h: &mut H, from: Pos2, to: Pos2) {
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(button(from, egui::PointerButton::Primary, true));
    h.step();
    for k in 1..=6 {
        h.event(egui::Event::PointerMoved(from + (to - from) * (k as f32 / 6.0)));
        h.step();
    }
    h.event(button(to, egui::PointerButton::Primary, false));
    steps(h, 3);
}

/// In Multiple Pages both rulers belong to the caret's page: the margin splitters of the
/// horizontal ruler lie over that page's width and the vertical ruler's over its height, and
/// they follow the caret to another page of the row and to the next row.
#[test]
fn the_rulers_span_the_caret_page_in_multiple_pages() {
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    a.run("text.insert", json!({"text": "One"})).unwrap();
    for text in ["Two", "Three", "Four"] {
        a.run("insert.pageBreak", json!({})).unwrap();
        a.run("text.insert", json!({"text": text})).unwrap();
    }
    a.run("view.ruler", json!({"value": true})).unwrap();
    a.run("edit.goto", json!({"page": 1})).unwrap();
    a.run("view.multiplePages", json!({})).unwrap();
    let mut h = window(a);
    h.run_steps(4);
    // The ruler's splitters: left and right across the top, top and bottom down the side.
    let across = |h: &H| (h.get_by_label("Left Margin").rect().center().x, h.get_by_label("Right Margin").rect().center().x);
    let down = |h: &H| (h.get_by_label("Top Margin").rect().center().y, h.get_by_label("Bottom Margin").rect().center().y);
    let within_x = |h: &H, r: Rect| {
        let (l, rt) = across(h);
        r.min.x <= l && l <= rt && rt <= r.max.x
    };
    let within_y = |h: &H, r: Rect| {
        let (t, b) = down(h);
        r.min.y <= t && t <= b && b <= r.max.y
    };
    // Every page of the layout on screen, those scrolled out of view too (production's `page_rects`).
    let rects: Vec<Rect> = h.state().canvas.page_rects.clone();
    assert!(rects.len() == 4 && (rects[0].min.y - rects[1].min.y).abs() < 1.0 && rects[1].min.x > rects[0].min.x, "pages side by side: {rects:?}");
    assert!(within_x(&h, rects[0]) && within_y(&h, rects[0]), "the rulers span page 1");
    assert!(!within_x(&h, rects[1]), "and not page 2, which sits beside it");

    // The caret moves to the second page of the row: the horizontal ruler follows it.
    h.state_mut().run("edit.goto", json!({"page": 2})).unwrap();
    h.run_steps(4);
    let rects: Vec<Rect> = h.state().canvas.page_rects.clone();
    assert!(within_x(&h, rects[1]), "the horizontal ruler follows the caret to page 2");
    assert!(within_y(&h, rects[1]));
    assert!(!within_x(&h, rects[0]));

    // And down to the next row: the vertical ruler moves to that page's height.
    let below = (0..rects.len()).find(|i| rects[*i].min.y > rects[0].min.y + 1.0).expect("a second row of pages");
    h.state_mut().run("edit.goto", json!({"page": below + 1})).unwrap();
    h.run_steps(4);
    let rects: Vec<Rect> = h.state().canvas.page_rects.clone();
    assert!(within_y(&h, rects[below]), "the vertical ruler spans page {}", below + 1);
    assert!(within_x(&h, rects[below]));
    assert!(!within_y(&h, rects[0]), "page 1 is in the row above");
}

/// An app with one comment ("Original") on some text, its balloon on screen.
pub(crate) fn comment_harness() -> (H, u32) {
    comment_harness_in(egui::vec2(1440.0, 900.0), 6)
}

/// [`comment_harness`] in a window of `size`, after `settle` frames.
pub(crate) fn comment_harness_in(size: egui::Vec2, settle: usize) -> (H, u32) {
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    a.run("text.insert", json!({"text": "Some text here"})).unwrap();
    a.run("select.text", json!({"text": "text"})).unwrap();
    let id = a.run("review.newComment", json!({"text": "Original"})).unwrap()["id"].as_u64().unwrap() as u32;
    a.run("view.commentsPane", json!({"value": false})).unwrap();
    (sized_window(a, size, Some(0.08), settle), id)
}

/// Click comment `id`'s balloon (from no selected balloon): the card is selected with no edit open (as in Word), then
/// a double click opens its message for editing, and takes the keyboard in its field.
pub(crate) fn click_balloon(h: &mut H, id: u32) {
    select_balloon_card(h, id);
    h.step();
}

pub(crate) fn select_balloon_card(h: &mut H, id: u32) {
    if h.state().canvas.balloon.is_some() {
        h.state_mut().canvas.balloon = None;
        h.step();
    }
    let card = h.state().canvas.balloon_rects.iter().find(|(i, _)| *i == id).map(|(_, r)| *r).expect("the comment has a balloon");
    click_at(h, card.left_top() + vec2(30.0, 8.0));
    h.step();
    assert_eq!(h.state().canvas.balloon, Some(id), "the click selected the balloon");
}

/// Types `text` into the field that has the keyboard.
pub(crate) fn type_in(h: &mut H, text: &str) {
    h.event(egui::Event::Text(text.into()));
    h.step();
}

/// Leave the comment field by clicking on the page (which also leaves the balloon).
pub(crate) fn leave_field(h: &mut H) {
    let at = h.state().canvas.shown_pages().into_iter().next().map(|(_, r)| r.center()).expect("a page is shown");
    click_at(h, at);
}

/// The text of comment `id` in the document.
pub(crate) fn comment_text(app: &WordApp, id: u32) -> String {
    let part = app.session.doc.comments[&id].part;
    app.session.doc.plain_text(StoryRef::Part(part))
}

/// A selected balloon's buttons work (pressing them is not a click on the page that
/// leaves the balloon): a new comment with no text resolves and deletes from its balloon.
#[test]
fn an_empty_comment_balloon_deletes() {
    for body in ["", "Some text here"] {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
        if !body.is_empty() {
            a.run("text.insert", json!({"text": body})).unwrap();
            a.run("select.text", json!({"text": "text"})).unwrap();
        }
        let id = a.run("review.newComment", json!({})).unwrap()["id"].as_u64().unwrap() as u32;
        a.run("view.commentsPane", json!({"value": false})).unwrap();
        let mut h = window_dt(a, Some(0.08));
        click_balloon(&mut h, id);
        let resolve = h.get_by_label("Resolve").rect().center();
        click_at(&mut h, resolve);
        assert!(h.state().session.doc.comments[&id].resolved, "{body:?}: Resolve worked");
        assert_eq!(h.state().canvas.balloon, Some(id), "{body:?}: the balloon stays selected");
        let del = h.get_by_label("Delete").rect().center();
        click_at(&mut h, del);
        assert!(h.state().session.doc.comments.is_empty(), "{body:?}: the empty comment was deleted");
    }
}

/// Clicking a balloon's Reply button, typing a reply and clicking away posts it as a
/// reply comment under the original, not a draft that silently disappears.
#[test]
fn replying_to_a_comment_from_its_balloon_posts_the_reply() {
    let (mut h, id) = comment_harness();
    select_balloon_card(&mut h, id);
    h.get_by_label("Reply").click();
    steps(&mut h, 3);
    type_in(&mut h, "A reply");
    leave_field(&mut h);
    let replies: Vec<u32> = h.state().session.doc.comments.iter().filter(|(_, c)| c.parent == Some(id)).map(|(k, _)| *k).collect();
    assert_eq!(replies.len(), 1, "{:?}", h.state().session.doc.comments);
    assert_eq!(comment_text(h.state(), replies[0]), "A reply");
}

/// Saving while a comment is still being typed saves what was typed.
#[test]
fn saving_writes_a_pending_comment_draft_first() {
    let (mut h, id) = comment_harness();
    click_balloon(&mut h, id);
    type_in(&mut h, "Typed ");
    let path = std::env::temp_dir().join(format!("doc4me-1348-save-{}.docx", std::process::id()));
    h.state_mut().run("file.save", json!({"path": path.to_string_lossy()})).unwrap();
    let text = comment_text(h.state(), id);
    assert!(text.contains("Typed"), "the draft was written before saving: {text:?}");
    assert!(!h.state().session.dirty, "and saved");
    let saved = doc4me_engine::io::open_path(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    let part = saved.comments.values().next().expect("the comment was saved").part;
    assert!(saved.plain_text(StoryRef::Part(part)).contains("Typed"), "the file has the typed text");
}

/// A right-click at `at`, the button pressed and released a frame apart.
pub(crate) fn right_click(h: &mut H, at: Pos2) {
    h.event(egui::Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(button(at, egui::PointerButton::Secondary, pressed));
        h.step();
    }
    steps(h, 2);
}

/// Where the open context menu's entry holding `label` is (an entry's label also has its
/// shortcut or submenu arrow, and the ribbon above the page may show the same name).
pub(crate) fn menu_entry(h: &H, label: &str) -> Option<Pos2> {
    let top = h.state().canvas.shown_pages().into_iter().next().map_or(0.0, |(_, r)| r.min.y);
    h.query_all_by_label_contains(label).map(|n| n.rect()).find(|r| r.min.y >= top).map(|r| r.center())
}

/// Picks `path` in the open context menu with the mouse: over each submenu on the way, then a
/// click on the last entry.
pub(crate) fn pick(h: &mut H, path: &[&str]) {
    let Some((last, submenus)) = path.split_last() else { return };
    for label in submenus {
        let at = menu_entry(h, label).expect(label);
        h.event(egui::Event::PointerMoved(at));
        steps(h, 2);
    }
    let at = menu_entry(h, last).expect(last);
    h.event(egui::Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(button(at, egui::PointerButton::Primary, pressed));
        h.step();
    }
    steps(h, 2);
}

/// The screen point of the caret at `pos`.
pub(crate) fn caret_point(h: &mut H, pos: &Pos) -> Pos2 {
    let c = h.state_mut().session.layout().caret(pos).expect("laid out");
    page_to_screen(h.state_mut(), c.page, c.x + 1.0, c.top + c.height / 2.0).expect("on screen")
}

/// A window on `text` as typed into an empty document.
pub(crate) fn text_window(text: &str) -> H {
    window(WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text(text)), Default::default()))
}

/// A double-click selects a word with the space after it, so the selection ends at the next word.
/// The Synonyms of a right click on the word are its own all the same, and replace it.
#[test]
fn the_synonyms_of_a_double_clicked_word_are_its_own() {
    let a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("A good big dog.")), Default::default());
    let mut h = window_dt(a, Some(1.0 / 60.0));
    let at = caret_point(&mut h, &Pos::body(0, 4));
    double_click_at(&mut h, at);
    assert_eq!(h.state().session.sel.focus, Pos::body(0, 7), "the selection ends at the next word");
    right_click(&mut h, at);
    pick(&mut h, &["Synonyms", "fine"]);
    assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), "A fine big dog.");
}

/// The right half of the space a double-click selected hits the selection's end, where the next
/// word starts: the Synonyms are still those of the selected word.
#[test]
fn the_right_half_of_a_double_clicked_trailing_space_is_for_the_selected_word() {
    let a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("A good big dog.")), Default::default());
    let mut h = window_dt(a, Some(1.0 / 60.0));
    let word = caret_point(&mut h, &Pos::body(0, 4));
    double_click_at(&mut h, word);
    assert_eq!(h.state().session.sel.focus, Pos::body(0, 7), "the selection ends at the next word");
    let end = caret_point(&mut h, &Pos::body(0, 7));
    right_click(&mut h, end - egui::vec2(3.0, 0.0));
    pick(&mut h, &["Synonyms", "fine"]);
    assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), "A fine big dog.");
}

/// A double-click selects every space after the word: the right half of the last of two spaces is
/// still for the selected word.
#[test]
fn the_right_half_of_two_selected_trailing_spaces_is_for_the_selected_word() {
    let a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("A good  big dog.")), Default::default());
    let mut h = window_dt(a, Some(1.0 / 60.0));
    let word = caret_point(&mut h, &Pos::body(0, 4));
    double_click_at(&mut h, word);
    assert_eq!(h.state().session.sel.focus, Pos::body(0, 8), "the selection ends at the next word");
    let end = caret_point(&mut h, &Pos::body(0, 8));
    right_click(&mut h, end - egui::vec2(3.0, 0.0));
    pick(&mut h, &["Synonyms", "fine"]);
    assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), "A fine  big dog.");
}

/// A selection of spaces only has no word in it: the right click on it has no proofing rows, and no
/// Synonyms for the words around it.
#[test]
fn a_selection_of_spaces_has_no_synonyms() {
    let mut h = text_window("A good  big dog.");
    let sel = doc4me_engine::Selection { anchor: Pos::body(0, 6), focus: Pos::body(0, 7) };
    h.state_mut().session.set_selection(sel.clone());
    steps(&mut h, 2);
    let at = caret_point(&mut h, &Pos::body(0, 6));
    right_click(&mut h, at);
    assert!(h.state().canvas.context_menu_open, "the menu is open");
    assert_eq!(h.state().session.sel, sel, "the selection is kept");
    assert!(menu_entry(&h, "Cut").is_some(), "the menu's rows are shown");
    assert!(menu_entry(&h, "Synonyms").is_none(), "but not Synonyms");
}

/// A list's indents come from its level, not from the paragraph or its style: the ruler's markers stand where the
/// page draws the bullet and the text, not at the margin.
#[test]
fn ruler_indent_markers_stand_at_a_list_paragraphs_bullet_and_text() {
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    a.run("text.insert", json!({"text": "Bread"})).unwrap();
    a.run("para.bullets", json!({})).unwrap();
    a.run("caret.home", json!({})).unwrap();
    a.run("view.ruler", json!({"value": true})).unwrap();
    let mut h = window(a);
    let marker = |h: &H, name: &str| h.query_all_by_label_contains(name).next().expect("the marker").rect().center().x;
    let (first, hanging) = (marker(&h, "First Line Indent"), marker(&h, "Hanging Indent"));
    let body_x = h.state_mut().session.layout().pages[0].body.x;
    let margin = page_to_screen(h.state_mut(), 0, body_x, 0.0).expect("on screen").x;
    let text = caret_screen(h.state_mut()).expect("the caret").0.x;
    assert!(margin < first && first < hanging, "the bullet is indented and the text hangs past it: {margin} {first} {hanging}");
    assert!((hanging - text).abs() < 1.5, "the hanging indent marker is over the start of the text: {hanging} vs {text}");
}

#[test]
fn rtl_odf_indent_drag_keeps_asymmetric_padding_on_the_correct_side() {
    use doc4me_doc::{
        Document, OdfLayout, Path, StoryRef,
        props::{Border, Borders},
    };
    let mut doc = Document::from_text("Sample");
    doc.settings.odf = Some(OdfLayout::default());
    let p = doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    p.props.bidi = Some(true);
    p.props.indent_left = Some(36.0);
    p.props.indent_right = Some(45.0);
    p.props.borders = Some(Borders {
        left: Some(Border { space: 9.0, ..Default::default() }),
        right: Some(Border { space: 27.0, ..Default::default() }),
        ..Default::default()
    });
    let mut a = WordApp::new(doc4me_engine::Session::new(doc), Default::default());
    a.run("view.ruler", json!({"value": true})).unwrap();
    let mut h = window_dt(a, Some(1.0 / 60.0));
    let marker = |h: &H, label: &str| h.query_all_by_label_contains(label).next().expect("indent marker").rect().center();
    let x0 = page_to_screen(h.state_mut(), 0, 0.0, 0.0).unwrap().x;
    let x36 = page_to_screen(h.state_mut(), 0, 36.0, 0.0).unwrap().x;
    for (label, screen_delta, start, end) in [("Left Indent", x0 - x36, 72.0, 45.0), ("Right Indent", x36 - x0, 72.0, 81.0)] {
        let from = marker(&h, label);
        let to = from + vec2(screen_delta, 0.0);
        drag_between(&mut h, from, to);
        let para = h.state().session.doc.para(StoryRef::Body, &Path::top(0)).unwrap();
        assert_eq!((para.props.indent_left, para.props.indent_right), (Some(start), Some(end)), "{label}");
        assert!((marker(&h, label).x - to.x).abs() < 2.0, "{label} jumps after release");
    }
}

/// A document with a table of contents and one heading added after it, so the table is stale.
pub(crate) fn toc_window() -> (H, usize) {
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_engine::sample::report()), Default::default());
    a.run("caret.docStart", json!({})).unwrap();
    a.run("references.toc", json!({})).unwrap();
    let h = window(a);
    let entry =
        h.state().session.doc.body.iter().position(|b| b.as_para().is_some_and(|p| p.props.style.as_deref() == Some("TOC1"))).expect("a TOC entry");
    (h, entry)
}

/// Appends a Heading 1 paragraph named `name` to the body.
pub(crate) fn add_heading(h: &mut H, name: &str) {
    use doc4me_doc::{Block, Paragraph, Path, props::CharProps};
    let end = h.state().session.doc.body.len();
    let heading = Paragraph::with_text(name, CharProps::default()).styled("Heading1");
    h.state_mut().session.doc.insert_block(StoryRef::Body, &Path::top(end), Block::Para(heading)).unwrap();
    h.state_mut().session.relayout();
    steps(h, 6);
}

/// #2182: after Update Field has refreshed a table of contents once, the context menu on it
/// still offers Update Field, so a later heading change can be brought in again.
#[test]
fn context_menu_on_a_toc_still_offers_update_field_after_an_update() {
    let (mut h, _) = toc_window();
    for round in 0..2 {
        let name = format!("Fresh heading {round}");
        add_heading(&mut h, &name);
        let entry = h
            .state()
            .session
            .doc
            .body
            .iter()
            .position(|b| b.as_para().is_some_and(|p| p.props.style.as_deref() == Some("TOC1")))
            .expect("a TOC entry");
        let at = caret_point(&mut h, &Pos::body(entry, 2));
        right_click(&mut h, at);
        assert!(menu_entry(&h, "Update Field").is_some(), "round {round}: Update Field is offered");
        pick(&mut h, &["Update Field"]);
        let text = h.state().session.doc.plain_text(StoryRef::Body);
        assert_eq!(text.matches(&name).count(), 2, "round {round}: the new heading is listed: {text}");
    }
}
