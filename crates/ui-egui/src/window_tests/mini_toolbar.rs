use super::*;
use crate::WordApp;
use crate::window_rig::BuildApp as _;
use egui::Rect;
use egui::accesskit::Role;
use egui::pos2;
use egui_kittest::kittest::NodeT;
use egui_kittest::kittest::Queryable;
use serde_json::Value;
use serde_json::json;

pub(crate) type H = egui_kittest::Harness<'static, WordApp>;

/// The whole window over a document with `pick` selected, run until the bar is up.
pub(crate) fn bar_over(pick: &str) -> H {
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    a.run("text.insert", json!({"text": "The quick brown fox jumps over the lazy dog"})).unwrap();
    a.run("select.text", json!({"text": pick})).unwrap();
    bar_over_app(a)
}

pub(crate) fn bar_over_app(a: WordApp) -> H {
    let mut h = crate::window_rig::builder().with_size(egui::Vec2::new(1440.0, 900.0)).build_app(a);
    steps(&mut h);
    h
}

pub(crate) fn steps(h: &mut H) {
    crate::window_rig::frames(h, 6);
}

pub(crate) fn click_at(h: &mut H, at: egui::Pos2) {
    h.event(egui::Event::PointerMoved(at));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
    }
    steps(h);
}

pub(crate) fn hover_at(h: &mut H, at: egui::Pos2) {
    h.event(egui::Event::PointerMoved(at));
    steps(h);
}

pub(crate) fn press_key(h: &mut H, key: egui::Key, modifiers: egui::Modifiers) {
    h.event(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
    steps(h);
    // A real key goes up again: a key never released reads as held, and a second press of it as its repeat.
    h.event(egui::Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers });
    steps(h);
}

pub(crate) fn format_state(h: &mut H) -> Value {
    h.state_mut().session.run("format.state", &json!({})).unwrap()
}

/// The canvas viewport; the bar and the context menu's members are shown inside it, the ribbon is not.
pub(crate) fn canvas(h: &H) -> Rect {
    h.state().canvas.canvas_rect.expect("the document is shown")
}

/// The member named `label` inside the canvas, if one is shown there.
pub(crate) fn member(h: &H, label: &str) -> Option<Rect> {
    let c = canvas(h);
    h.query_all_by_label(label).map(|n| n.rect()).find(|r| c.contains_rect(*r))
}

/// Whether the selection bar's members are shown over the document.
pub(crate) fn bar_shown(h: &H) -> bool {
    member(h, "Bold").is_some()
}

/// The topmost node named `label`: the ribbon's, since it is above the document.
pub(crate) fn ribbon_member(h: &H, label: &str) -> egui::Pos2 {
    h.get_all_by_label(label).map(|n| n.rect().center()).min_by(|a, b| a.y.total_cmp(&b.y)).expect("the ribbon has the control")
}

pub(crate) fn size_box(h: &H) -> Rect {
    let c = canvas(h);
    h.query_all_by_role(Role::EditableComboBox)
        .map(|n| n.rect())
        .filter(|r| c.contains_rect(*r))
        .max_by(|a, b| a.min.x.total_cmp(&b.min.x))
        .expect("the bar has a size box")
}

pub(crate) fn font_box(h: &H) -> Rect {
    let c = canvas(h);
    h.query_all_by_role(Role::EditableComboBox)
        .map(|n| n.rect())
        .filter(|r| c.contains_rect(*r))
        .min_by(|a, b| a.min.y.total_cmp(&b.min.y).then(a.min.x.total_cmp(&b.min.x)))
        .expect("the bar has a font box")
}

pub(crate) fn open_list_of(h: &mut H, boxed: Rect) {
    click_at(h, pos2(boxed.max.x + 8.0, boxed.center().y));
}

/// The arrow of the bar's split button named `label`: the member that opens a popup.
pub(crate) fn split_arrow(h: &H, label: &str) -> Rect {
    let c = canvas(h);
    let nodes: Vec<(Rect, bool)> = h
        .query_all_by_label_contains(label)
        .filter(|n| c.contains_rect(n.rect()))
        .map(|n| (n.rect(), n.accesskit_node().has_popup().is_some()))
        .collect();
    // The arrow is its own button, named "<label> options" (`colors::split_with`); the main part keeps the label.
    let arrow_name = format!("{label} options");
    let named = h.query_all_by_label(arrow_name.as_str()).map(|n| n.rect()).find(|r| c.contains_rect(*r));
    named
        .or_else(|| nodes.iter().find(|(_, popup)| *popup).map(|(r, _)| *r))
        .or_else(|| nodes.iter().max_by(|a, b| a.0.min.x.total_cmp(&b.0.min.x)).map(|(r, _)| *r))
        .expect("the bar has the split button")
}

/// The bar's formatting controls are stacked into two rows: Row 2 controls (Bold,
/// Align Left) sit strictly below Row 1 controls (Font, Font Size) rather than side-by-side.
#[test]
fn formatting_controls_stack_into_two_rows() {
    let h = bar_over("brown fox");
    let font = font_box(&h);
    let size = size_box(&h);
    let bold = member(&h, "Bold").expect("the bar has Bold");
    let align_left = member(&h, "Align Left").expect("the bar has Align Left");
    let grow = member(&h, "Increase Font Size").expect("the bar has Increase Font Size");
    let shrink = member(&h, "Decrease Font Size").expect("the bar has Decrease Font Size");

    // Row 1 controls sit on the top row together and align in height.
    assert!((font.min.y - size.min.y).abs() < 1.0, "Font and Font Size must share Row 1: font {font:?}, size {size:?}");
    assert!((grow.min.y - size.min.y).abs() < 1.0, "Grow Font and Font Size must share Row 1: grow {grow:?}, size {size:?}");
    assert!((shrink.min.y - size.min.y).abs() < 1.0, "Shrink Font and Font Size must share Row 1: shrink {shrink:?}, size {size:?}");
    assert!((grow.height() - size.height()).abs() < 2.0, "grow height ({}) aligns with row 1 height ({})", grow.height(), size.height());
    assert!((shrink.height() - size.height()).abs() < 2.0, "shrink height ({}) aligns with row 1 height ({})", shrink.height(), size.height());

    // Row 2 controls sit on the second row together.
    assert!((bold.min.y - align_left.min.y).abs() < 1.0, "Bold and Align Left must share Row 2: bold {bold:?}, align_left {align_left:?}");

    // Row 2 controls sit strictly below Row 1 controls.
    assert!(bold.min.y >= font.max.y, "Bold ({bold:?}) must sit strictly below Font ({font:?})");
    assert!(bold.min.y >= size.max.y, "Bold ({bold:?}) must sit strictly below Font Size ({size:?})");
    assert!(align_left.min.y >= font.max.y, "Align Left ({align_left:?}) must sit strictly below Font ({font:?})");
    assert!(align_left.min.y >= size.max.y, "Align Left ({align_left:?}) must sit strictly below Font Size ({size:?})");
}

/// Hovering the split buttons for highlight and font colour previews their command.
#[test]
fn hovering_the_colour_buttons_previews_their_colour() {
    let mut h = bar_over("brown fox");
    let viewport = canvas(&h);
    for (label, id) in [("Text Highlight Color", "format.highlight"), ("Font Color", "format.color")] {
        let r = member(&h, label).expect("the bar has the button");
        assert!(viewport.contains_rect(r), "{label} is inside viewport");
        hover_at(&mut h, r.center());
        let previewed = h.state().canvas.command_preview.clone();
        assert!(previewed.is_some_and(|(p, _)| p == id), "{label} previews {id}");
    }
}

/// An alignment preview moves the previewed selection; the bar stays anchored to the live
/// selection so the hovered button remains under the pointer.
#[test]
fn the_bar_stays_put_under_an_alignment_preview() {
    let mut h = bar_over("brown fox");
    let anchor = h.state().canvas.mini_anchor.unwrap();
    let align_right = member(&h, "Align Right").expect("the bar has Align Right");
    hover_at(&mut h, align_right.center());
    assert_eq!(h.state().canvas.command_preview, Some(("para.alignRight".to_string(), json!({}))));
    assert_eq!(h.state().canvas.mini_anchor, Some(anchor), "the alignment preview must not move the toolbar");
}

#[test]
fn context_menu_toolbar_respects_read_mode_and_the_toolbar_preference() {
    for read_mode in [false, true] {
        let mut h = bar_over("brown fox");
        h.state_mut().session.view.read_mode = read_mode;
        h.state_mut().ui.mini_toolbar = read_mode;
        h.state_mut().run("ui.contextMenu", json!({})).unwrap();
        steps(&mut h);
        assert!(h.state().canvas.context_menu_open, "the text menu remains available");
        let top = canvas(&h).top();
        assert!(member(&h, "Bold").is_none(), "the context toolbar is suppressed, read_mode={read_mode}");
        assert!(h.query_all_by_label_contains("Copy").any(|n| n.rect().min.y > top), "the menu still offers Copy");
    }
}

/// The command panel under the context toolbar keeps its own width, not stretched by the toolbar.
#[test]
fn context_menu_panel_keeps_its_own_width_under_the_toolbar() {
    let copy_width = |toolbar: bool| {
        let mut h = bar_over("brown fox");
        h.state_mut().ui.mini_toolbar = toolbar;
        h.state_mut().run("ui.contextMenu", json!({})).unwrap();
        steps(&mut h);
        let top = canvas(&h).top();
        let copy = h.query_all_by_label_contains("Copy").map(|n| n.rect()).find(|r| r.min.y > top).expect("the menu has Copy");
        let bar = h.query_all_by_label("Justify").map(|n| n.rect()).find(|r| r.min.y > top);
        (copy, bar)
    };
    let (plain, _) = copy_width(false);
    let (copy, justify) = copy_width(true);
    let justify = justify.expect("the context toolbar is shown");
    assert!((copy.width() - plain.width()).abs() < 0.5, "panel {} vs plain menu {}", copy.width(), plain.width());
    assert!(copy.max.x + 20.0 < justify.max.x, "the panel ({copy:?}) is narrower than the toolbar ({justify:?})");
}

#[test]
fn escape_in_a_ribbon_list_does_not_open_the_context_menu() {
    let mut h = bar_over("brown fox");
    let current = format_state(&mut h).get("size").and_then(Value::as_f64).unwrap_or_default();
    let current = if current.fract() == 0.0 { format!("{current:.0}") } else { current.to_string() };
    let size = h
        .get_all_by_role(Role::EditableComboBox)
        .filter(|n| n.value().as_deref() == Some(current.as_str()))
        .map(|n| n.rect())
        .min_by(|a, b| a.min.y.total_cmp(&b.min.y))
        .expect("the ribbon has a size field");
    // The list ends on its last whole row and scrolls the rest, so 28 is not in it unscrolled.
    click_at(&mut h, pos2(size.max.x + 8.0, size.center().y));
    let list_open = |h: &H| h.query_all_by_label("24").next().is_some();
    assert!(list_open(&h), "the size list is open");
    press_key(&mut h, egui::Key::Escape, Default::default());
    assert!(!list_open(&h), "Escape closes the size list");
    assert!(!h.state().canvas.context_menu_open, "dismissing another popup must not open the text context menu");
}

/// Turning to the ribbon puts the bar away (it covered the ribbon's drop-downs); it comes back
/// for the next selection, even one over the same text.
#[test]
fn a_click_on_the_ribbon_puts_the_bar_away_until_the_selection_changes() {
    let mut h = bar_over("brown fox");
    assert!(visible(h.state()) && bar_shown(&h), "the bar is up over the selection");
    let at = ribbon_member(&h, "Bold");
    click_at(&mut h, at);
    assert_eq!(format_state(&mut h).get("bold"), Some(&json!(true)), "the click ran the ribbon's Bold");
    assert!(!visible(h.state()), "a click on the ribbon puts the bar away");
    assert!(!bar_shown(&h), "the members are no longer drawn");

    h.state_mut().run("select.text", json!({"text": "lazy"})).unwrap();
    steps(&mut h);
    assert!(visible(h.state()) && bar_shown(&h), "a new selection brings the bar back");

    let at = ribbon_member(&h, "Bold");
    click_at(&mut h, at);
    assert!(!bar_shown(&h));
    // A press in the document selects the same text again: the bar comes back.
    let (from, to) = {
        let layout = h.state_mut().session.layout();
        let a = layout.caret(&doc4me_doc::Pos::body(0, 35)).unwrap();
        let b = layout.caret(&doc4me_doc::Pos::body(0, 39)).unwrap();
        (
            crate::canvas::page_to_screen(h.state_mut(), a.page, a.x, a.top + a.height / 2.0).unwrap(),
            crate::canvas::page_to_screen(h.state_mut(), b.page, b.x, b.top + b.height / 2.0).unwrap(),
        )
    };
    h.event(egui::Event::PointerMoved(from));
    h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
    crate::window_rig::frame(&mut h);
    h.event(egui::Event::PointerMoved(to));
    crate::window_rig::frame(&mut h);
    h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
    steps(&mut h);
    assert!(bar_shown(&h), "a press in the document brings the bar back for the same text");
}

/// The ribbon's size list hangs over the page: picking from it is no press in the document, so
/// the bar stays away.
#[test]
fn picking_from_a_ribbon_list_over_the_page_keeps_the_bar_away() {
    let mut h = bar_over("brown fox");
    let size = format_state(&mut h).get("size").and_then(Value::as_f64).unwrap_or_default();
    let size = if size.fract() == 0.0 { format!("{size:.0}") } else { size.to_string() };
    let size_box = h
        .get_all_by_role(Role::EditableComboBox)
        .filter(|n| n.value().as_deref() == Some(size.as_str()))
        .map(|n| n.rect())
        .min_by(|a, b| a.min.y.total_cmp(&b.min.y))
        .expect("the ribbon has a size box");
    click_at(&mut h, pos2(size_box.max.x + 8.0, size_box.center().y));
    assert!(!bar_shown(&h), "opening the ribbon's list puts the bar away");
    let item = h.get_by_label("24").rect().center();
    assert!(canvas(&h).contains(item), "the list's 24 should hang over the page for this test");
    click_at(&mut h, item);
    assert_eq!(format_state(&mut h).get("size").and_then(Value::as_f64), Some(24.0), "the ribbon's size list applied 24 pt");
    assert!(!visible(h.state()) && !bar_shown(&h), "the bar stays away after a pick from the ribbon's list");
}

/// Picking from one of the bar's own lists keeps the bar up: a press in its popup is not "outside".
#[test]
fn picking_from_the_bars_own_list_keeps_it() {
    let mut h = bar_over("brown fox");
    let b = size_box(&h);
    open_list_of(&mut h, b);
    let twenty = h.get_by_label("20").rect().center();
    click_at(&mut h, twenty);
    assert_eq!(format_state(&mut h).get("size").and_then(Value::as_f64), Some(20.0), "the bar's size list applied 20 pt");
    assert!(visible(h.state()) && bar_shown(&h), "the bar stays up after its own list is used");
}

/// Picking Automatic from the bar's font-colour list hands the keyboard back to the document.
#[test]
fn the_font_colour_menus_automatic_returns_focus_to_the_document() {
    let mut h = bar_over("brown fox");
    h.state_mut().run("format.color", json!({"color": "FF0000"})).unwrap();
    steps(&mut h);
    let arrow = split_arrow(&h, "Font Color");
    click_at(&mut h, arrow.center());
    assert!(!h.state().canvas.focused, "the open list holds the keyboard");
    let automatic = h.get_by_label_contains("Automatic").rect().center();
    click_at(&mut h, automatic);
    assert!(h.state().canvas.focused, "Automatic returns focus to the document");
    assert_ne!(format_state(&mut h).get("color"), Some(&json!("FF0000")), "the pick ran the font colour command");
}

/// A pick from the bar's highlight grid hands the keyboard back to the document.
#[test]
fn picking_a_highlight_swatch_returns_focus_to_the_document() {
    let mut h = bar_over("brown fox");
    let arrow = split_arrow(&h, "Text Highlight Color");
    click_at(&mut h, arrow.center());
    assert!(!h.state().canvas.focused, "the open list holds the keyboard");
    let first = h.query_all_by_label_contains("Yellow").next().expect("the list shows a swatch").rect().center();
    click_at(&mut h, first);
    assert!(h.state().canvas.focused, "the swatch pick returns focus to the document");
    assert!(format_state(&mut h).get("highlight").is_some_and(|v| !v.is_null()), "the swatch applied a highlight");
}

pub(crate) fn type_size(h: &mut H, typed: &str) {
    let at = size_box(h).center();
    click_at(h, at);
    press_key(h, egui::Key::A, egui::Modifiers { ctrl: true, command: true, ..Default::default() });
    h.event(egui::Event::Text(typed.into()));
    steps(h);
}

/// Enter takes the field's text even when it also matches the start of a listed size.
#[test]
fn a_size_typed_into_the_bar_size_box_applies_on_enter() {
    let mut h = bar_over("brown fox");
    for typed in ["20", "16.5", "4", "4", "1"] {
        h.state_mut().run("select.text", json!({"text": "brown fox"})).unwrap();
        steps(&mut h);
        let selection = h.state().session.sel.clone();
        let before = format_state(&mut h).get("size").and_then(Value::as_f64);
        type_size(&mut h, typed);
        assert_eq!(format_state(&mut h).get("size").and_then(Value::as_f64), before, "typing {typed} alone changes nothing");
        press_key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
        assert_eq!(format_state(&mut h).get("size").and_then(Value::as_f64), typed.parse::<f64>().ok(), "Enter applies the typed size {typed}");
        assert_eq!(h.state().session.sel, selection, "the selection stays");
    }
}

/// The bar marks the alignment as seen on the page, which is what its buttons set.
#[test]
fn the_alignment_buttons_mark_the_paragraph_as_it_is_seen() {
    let cases: [(&str, &[&str], &str); 4] = [
        ("سلام دنیا", &["select.all"], "Align Left"),
        ("سلام دنیا", &["select.all", "para.rtl"], "Align Right"),
        ("سلام دنیا", &["select.all", "para.rtl", "para.alignLeft"], "Align Left"),
        ("One two", &["select.all", "para.alignRight"], "Align Right"),
    ];
    for (text, commands, lit) in cases {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text(text)), Default::default());
        commands.iter().for_each(|id| drop(a.run(id, json!({})).unwrap()));
        let h = bar_over_app(a);
        let [bar, _] = h.ctx.data(|d| d.get_temp::<[Rect; 2]>(shown_id())).expect("the bar is shown");
        for side in ["Align Left", "Align Right"] {
            let on = h
                .query_all_by_role_and_label(Role::Button, side)
                .find(|n| bar.contains(n.rect().center()))
                .map(|n| n.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True));
            assert_eq!(on, Some(side == lit), "{text:?} {commands:?}: {side}");
        }
    }
}

/// The bar stands by what is seen of the selection, wherever its first line has been scrolled.
#[test]
fn the_anchor_is_the_topmost_line_in_view() {
    let clip = Rect::from_min_max(pos2(0.0, 150.0), pos2(1000.0, 800.0));
    let line = |x: f32, y: f32, w: f32| Rect::from_min_size(pos2(x, y), egui::Vec2::new(w, 20.0));
    let (above, first, later) = (line(100.0, -200.0, 200.0), line(120.0, 200.0, 200.0), line(900.0, 230.0, 50.0));
    assert_eq!(visible_anchor([above, later, first], clip, false), Some(first));
    assert_eq!(visible_anchor([line(100.0, 140.0, 200.0)], clip, false).map(|r| (r.min.y, r.height())), Some((150.0, 10.0)), "cut at the view");
    assert_eq!(visible_anchor([above, line(100.0, 805.0, 9.0), line(100.0, 130.0, 9.0)], clip, false), None);
    assert_eq!(visible_anchor([line(f32::NAN, 200.0, 9.0)], clip, false), None);
    // A right-to-left line of several runs starts at the right of them all.
    let runs = [line(200.0, 200.0, 50.0), line(300.0, 200.0, 50.0), line(250.0, 200.0, 50.0), later];
    assert_eq!(visible_anchor(runs, clip, true), Some(line(200.0, 200.0, 150.0)));
    assert_eq!(visible_anchor(runs, clip, false), Some(runs[0]));
}

/// A button that switches something says whether it is on; one that just does something doesn't.
#[test]
fn buttons_say_whether_they_are_pressed() {
    use egui::accesskit::Toggled;
    let mut h = bar_over("brown fox");
    let state = |h: &H, name: &str| h.query_all_by_role_and_label(Role::Button, name).map(|n| n.accesskit_node().toggled()).collect::<Vec<_>>();
    // On the ribbon and in the bar alike.
    assert_eq!(state(&h, "Bold"), [Some(Toggled::False); 2]);
    h.state_mut().run("format.bold", json!({})).unwrap();
    steps(&mut h);
    assert_eq!(state(&h, "Bold"), [Some(Toggled::True); 2]);
    assert!(state(&h, "Increase Font Size").iter().all(Option::is_none));
}
